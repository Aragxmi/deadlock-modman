"""Client for the GameBanana API that the website itself uses (apiv11)."""

from __future__ import annotations

import hashlib
import html
import os
import re
import threading
from dataclasses import dataclass, field
from pathlib import Path
from urllib.parse import urlsplit

import certifi
import requests

from . import VERSION

GAME_ID = 20948
SITE = "https://gamebanana.com"
MODELS = {"Mod": "mods", "Sound": "sounds"}
SORTS = [
    ("Most downloaded", "Generic_MostDownloaded"),
    ("New and updated", "Generic_NewAndUpdated"),
    ("Newest", "Generic_Newest"),
    ("Most liked", "Generic_MostLiked"),
    ("Most viewed", "Generic_MostViewed"),
    ("A to Z", "Generic_Alphabetically"),
]
_PAGE = 24


class GameBananaError(Exception):
    pass


class Cancelled(Exception):
    pass


@dataclass
class ModFile:
    id: int
    name: str
    size: int
    added: int
    downloads: int
    md5: str
    version: str
    description: str
    url: str
    clean: bool
    archived: bool


@dataclass
class ModCard:
    model: str
    id: int
    name: str
    author: str
    author_url: str
    category: str
    subcategory: str
    version: str
    likes: int
    views: int
    added: int
    updated: int
    mature: bool
    thumb: str
    has_files: bool = True

    @property
    def key(self) -> tuple[str, int]:
        return self.model, self.id

    @property
    def url(self) -> str:
        return f"{SITE}/{MODELS[self.model]}/{self.id}"


@dataclass
class ModPage:
    card: ModCard
    files: list[ModFile]
    images: list[str] = field(default_factory=list)
    text: str = ""
    license: str = ""


@dataclass
class Page:
    cards: list[ModCard]
    total: int
    last: bool


def _int(value) -> int:
    try:
        return int(value or 0)
    except (TypeError, ValueError):
        return 0


def _str(value) -> str:
    return html.unescape(value).strip() if isinstance(value, str) else ""


def _obj(value) -> dict:
    return value if isinstance(value, dict) else {}


def _rows(value) -> list[dict]:
    return [v for v in value if isinstance(v, dict)] if isinstance(value, list) else []


def _https(url) -> str:
    return url if isinstance(url, str) and (url.startswith("https://") or _local(url)) else ""


def _local(url: str) -> bool:
    base = os.environ.get("DEADBOLT_API_BASE", "")
    return bool(base) and url.startswith(base)


def parse_images(record: dict, sizes=("_sFile530", "_sFile")) -> list[str]:
    out = []
    for img in _rows(_obj(record.get("_aPreviewMedia")).get("_aImages")):
        base = _str(img.get("_sBaseUrl"))
        name = next((n for s in sizes if (n := _str(img.get(s)))), "")
        if base and name and _https(f"{base}/{name}"):
            out.append(f"{base}/{name}")
    return out


def parse_card(r: dict, model: str = "") -> ModCard | None:
    model = _str(r.get("_sModelName")) or model
    if model not in MODELS or not _int(r.get("_idRow")):
        return None
    root = _obj(r.get("_aRootCategory")) or _obj(r.get("_aSuperCategory")) or _obj(r.get("_aCategory"))
    sub = _obj(r.get("_aSubCategory"))
    if not sub and _obj(r.get("_aSuperCategory")):
        sub = _obj(r.get("_aCategory"))
    who = _obj(r.get("_aSubmitter"))
    images = parse_images(r)
    version = _str(r.get("_sVersion"))
    if not any(ch.isdigit() for ch in version):
        version = ""  # some authors write a color here, such as "RED"
    return ModCard(
        model=model,
        id=_int(r.get("_idRow")),
        name=_str(r.get("_sName")) or "Untitled",
        author=_str(who.get("_sName")) or "Unknown author",
        author_url=_https(who.get("_sProfileUrl")),
        category=_str(root.get("_sName")),
        subcategory=_str(sub.get("_sName")),
        version=version,
        likes=_int(r.get("_nLikeCount")),
        views=_int(r.get("_nViewCount")),
        added=_int(r.get("_tsDateAdded")),
        updated=_int(r.get("_tsDateUpdated")) or _int(r.get("_tsDateAdded")),
        mature=_str(r.get("_sInitialVisibility")) in ("warn", "hide") or bool(r.get("_aContentRatings")),
        thumb=images[0] if images else "",
        has_files=r.get("_bHasFiles", True) is not False,
    )


def parse_files(r: dict) -> list[ModFile]:
    out = []
    for key, archived in (("_aFiles", False), ("_aArchivedFiles", True)):
        for f in _rows(r.get(key)):
            url = _https(f.get("_sDownloadUrl"))
            if not url or not _int(f.get("_idRow")):
                continue
            out.append(ModFile(
                id=_int(f.get("_idRow")),
                name=_str(f.get("_sFile")) or "download",
                size=_int(f.get("_nFilesize")),
                added=_int(f.get("_tsDateAdded")),
                downloads=_int(f.get("_nDownloadCount")),
                md5=_str(f.get("_sMd5Checksum")).lower(),
                version=_str(f.get("_sVersion")),
                description=_str(f.get("_sDescription")),
                url=url,
                clean=_str(f.get("_sAvResult")) in ("clean", "") and _str(f.get("_sAnalysisResult")) in ("ok", ""),
                archived=archived or bool(f.get("_bIsArchived")),
            ))
    return out


def parse_link(text: str) -> tuple[str, int, int] | None:
    """Read a mod link. Returns (model, mod id, file id); a file id of 0 means "ask".

    Accepts https://gamebanana.com/mods/123 and the 1-Click form
    deadlock-mod-manager:https://gamebanana.com/mmdl/456,Mod,123
    """
    text = text.strip()
    m = re.fullmatch(r"[a-z][a-z0-9+.\-]*:(?://)?(?:https?:/{1,2})?(?:www\.)?gamebanana\.com/(?:mmdl|dl)/(\d{1,12})"
                     r"(?:,|%2C)(Mod|Sound)(?:,|%2C)(\d{1,12})(?:(?:,|%2C).*)?/?", text, re.I)
    if m:
        return m.group(2).capitalize(), int(m.group(3)), int(m.group(1))
    m = re.fullmatch(r"(?:https?://)?(?:www\.)?gamebanana\.com/(mods|sounds)/(?:download/)?(\d{1,12})(?:[/?#].*)?",
                     text, re.I)
    if m:
        return ("Mod" if m.group(1).lower() == "mods" else "Sound"), int(m.group(2)), 0
    return None


class GameBanana:
    def __init__(self) -> None:
        self.base = os.environ.get("DEADBOLT_API_BASE", SITE) + "/apiv11"
        self._local = threading.local()
        self._categories: dict[tuple[str, int], list[tuple[int, str]]] = {}

    @property
    def _http(self) -> requests.Session:
        # A requests session is not safe to share between threads.
        s = getattr(self._local, "session", None)
        if s is None:
            s = requests.Session()
            s.headers["User-Agent"] = f"Deadbolt/{VERSION} (Linux; Deadlock mod manager)"
            if not any(os.environ.get(k) for k in ("REQUESTS_CA_BUNDLE", "CURL_CA_BUNDLE")):
                s.verify = certifi.where()
            self._local.session = s
        return s

    def _get(self, path: str, params: dict | None = None):
        try:
            r = self._http.get(f"{self.base}/{path}", params=params, timeout=(10, 30))
        except requests.exceptions.SSLError as e:
            raise GameBananaError("The secure connection to GameBanana failed. Check the clock on this computer.") from e
        except requests.RequestException as e:
            raise GameBananaError("GameBanana cannot be reached. Check the internet connection.") from e
        try:
            data = r.json()
        except ValueError:
            data = None
        if isinstance(data, dict) and data.get("_sErrorCode"):
            if data["_sErrorCode"] == "NO_SUCH_RECORD":
                raise GameBananaError("This page no longer exists on GameBanana.")
            raise GameBananaError(f"GameBanana refused the request: {_str(data.get('_sErrorMessage'))}")
        if r.status_code == 429:
            raise GameBananaError("GameBanana received too many requests. Wait one minute, then try again.")
        if r.status_code >= 400 or data is None:
            raise GameBananaError(f"GameBanana returned an error ({r.status_code}). Try again later.")
        return data

    # Browse

    def browse(self, model: str, page: int = 1, sort: str = SORTS[0][1], category: int = 0, query: str = "") -> Page:
        query = query.strip()
        if query and not category:
            if len(query) < 2:
                raise GameBananaError("Type at least two letters to search.")
            data = self._get("Util/Search/Results", {
                "_sModelName": model, "_sOrder": "best_match", "_idGameRow": GAME_ID,
                "_sSearchString": query, "_nPage": page,
            })
        else:
            params = {"_nPerpage": _PAGE, "_nPage": page, "_sSort": sort}
            if category:
                params["_aFilters[Generic_Category]"] = category
            else:
                params["_aFilters[Generic_Game]"] = GAME_ID
            if query:
                params["_aFilters[Generic_Name]"] = f"contains,{query}"
            data = self._get(f"{model}/Index", params)
        data = _obj(data)
        meta = _obj(data.get("_aMetadata"))
        rows = _rows(data.get("_aRecords"))
        total, per = _int(meta.get("_nRecordCount")), _int(meta.get("_nPerpage")) or _PAGE
        cards = [c for r in rows if (c := parse_card(r, model)) and c.has_files]
        return Page(cards, total, not rows or page * per >= total)

    def categories(self, model: str, parent: int = 0) -> list[tuple[int, str]]:
        key = (model, parent)
        if key not in self._categories:
            params = {"_sSort": "a_to_z", "_bShowEmpty": "true"}
            params["_idCategoryRow" if parent else "_idGameRow"] = parent or GAME_ID
            rows = _rows(self._get(f"{model}/Categories", params))
            self._categories[key] = [(_int(r.get("_idRow")), _str(r.get("_sName"))) for r in rows]
        return self._categories[key]

    def page(self, model: str, mod_id: int) -> ModPage:
        if model not in MODELS:
            raise GameBananaError("This kind of GameBanana page is not supported.")
        r = _obj(self._get(f"{model}/{int(mod_id)}/ProfilePage"))
        game = _int(_obj(r.get("_aGame")).get("_idRow"))
        if game and game != GAME_ID:
            raise GameBananaError("This page is for a different game, not Deadlock.")
        if r.get("_bIsTrashed") or r.get("_bIsWithheld"):
            raise GameBananaError("GameBanana has removed or withheld this mod.")
        card = parse_card(r, model)
        if card is None:
            raise GameBananaError("GameBanana returned a page that the app cannot read.")
        text = r.get("_sText") if isinstance(r.get("_sText"), str) else ""
        return ModPage(card, parse_files(r), parse_images(r, ("_sFile800", "_sFile", "_sFile530")), text,
                       re.sub(r"<[^>]+>", "", _str(r.get("_sLicense"))))

    def files(self, model: str, mod_id: int) -> list[ModFile]:
        """All files of a mod, with the replaced ones marked as archived."""
        r = _obj(self._get(f"{model}/{int(mod_id)}/DownloadPage"))
        if r.get("_bIsTrashed") or r.get("_bIsWithheld"):
            raise GameBananaError("GameBanana has removed or withheld this mod.")
        return parse_files(r)

    # Download

    def image(self, url: str) -> bytes:
        host = urlsplit(url).hostname or ""
        if not _local(url) and not (host == "gamebanana.com" or host.endswith(".gamebanana.com")):
            raise GameBananaError("The image is not on GameBanana.")
        try:
            r = self._http.get(url, timeout=(10, 30))
            r.raise_for_status()
            return r.content
        except requests.RequestException as e:
            raise GameBananaError("The image could not be loaded.") from e

    def download(self, file: ModFile, target: Path, progress=lambda done, total: None,
                 cancelled=lambda: False) -> None:
        digest = hashlib.md5(usedforsecurity=False)
        done = 0
        try:
            with self._http.get(file.url, stream=True, timeout=(15, 60)) as r:
                r.raise_for_status()
                total = _int(r.headers.get("Content-Length")) or file.size
                with open(target, "wb") as f:
                    for chunk in r.iter_content(256 * 1024):
                        if cancelled():
                            raise Cancelled()
                        f.write(chunk)
                        digest.update(chunk)
                        done += len(chunk)
                        progress(done, total)
        except requests.RequestException as e:
            raise GameBananaError("The download stopped before the end. Try again.") from e
        except OSError as e:
            raise GameBananaError(f"The download could not be saved: {e.strerror}.") from e
        if file.md5 and digest.hexdigest() != file.md5:
            raise GameBananaError("The downloaded file does not match GameBanana's checksum, so it was not installed.")


# Updates


def find_update(files: list[ModFile], installed_id: int, installed_added: int,
                installed_version: str) -> tuple[list[ModFile], bool]:
    """Return (newer current files, whether the author replaced the installed one)."""
    current = [f for f in files if not f.archived]
    mine = next((f for f in files if f.id == installed_id), None)
    if mine is None or mine.archived:
        since = installed_added or (mine.added if mine else 0)
        return [f for f in current if f.added > since], True
    # The author left the old file up and added a newer version next to it.
    old = (mine.version or installed_version).lower().lstrip("v")
    return [f for f in current if f.added > mine.added + 60 and f.version and old
            and f.version.lower().lstrip("v") != old], False


def _words(name: str) -> str:
    stem = re.sub(r"\.(zip|rar|7z|vpk)$", "", name.lower())
    stem = re.sub(r"_[0-9a-f]{5}$", "", stem)  # GameBanana adds this to repeated names
    return re.sub(r"[^a-z]+", "", stem)


def same_variant(options: list[ModFile], replaced: bool, file_name: str, description: str) -> ModFile | None:
    """Pick the new version of the file that the user has. None means "ask"."""
    if replaced and len(options) == 1:
        return options[0]
    for test in (
        lambda f: bool(description) and f.description.lower() == description.lower(),
        lambda f: _words(f.name) == _words(file_name),
    ):
        hits = [f for f in options if test(f)]
        if len(hits) == 1:
            return hits[0]
    return None
