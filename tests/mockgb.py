"""A local copy of the GameBanana API. The response shapes come from the live site."""
import hashlib, io, json, random, re, subprocess, tempfile, threading, time
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path
from urllib.parse import parse_qs, urlsplit

from conftest import make_vpk

HEROES = [("33306", "Abrams"), ("33311", "Haze"), ("33324", "Vindicta"), ("33327", "Wraith"), ("33328", "Yamato")]
CATS = [("47611", "Animations"), ("33331", "Gameplay Modifications"), ("31713", "HUD"), ("37225", "Maps"),
        ("33154", "Model Replacement"), ("31710", "Other/Misc"), ("46154", "Quality of Life/Fixes"), ("33295", "Skins")]
SCATS = [("6270", "Abilities"), ("6310", "Gameplay Events"), ("5842", "In-Game Music"), ("5895", "Killstreak Music")]
BASE_MODS = [
    (650634, "QOL Lock [INSTANT SAVE/LOAD UPDATE]", "civo", "46154", None, "4.1.1", 330, 271661, "show"),
    (601444, "Always Show Passive Items and Actives Icons", "Hanturaya", "46154", None, "2v", 81, 168587, "show"),
    (694568, "Vatican Vindicta (CITY NEVERS SLEEPS)", "neoNote", "33295", "33324", "1.2.3", 167, 37547, "show"),
    (762263, "\u3010Little Missing Stars\u3011 Celeste", "shiron__", "33295", "33311", "1.02", 19, 955, "show"),
    (705478, "Deadlock Flattened", "Frebdyy", "31713", None, "V4", 53, 7208, "show"),
    (730715, "Custom Vindicta scope (cyan dot)", "vveil", "33295", "33324", "", 0, 1872, "show"),
    (763735, "Crates to Portal 2 Cubes!", "MatTrot", "33154", None, "2.0", 1, 84, "show"),
    (689161, "A mod with a content warning", "someone", "33295", "33324", "", 23, 18657, "warn"),
    (652434, "Runescape Vindicta", "Lazy Spongie", "33295", "33324", "2", 58, 19866, "show"),
]


class Mock:
    def __init__(self, extra=60):
        self.tmp = Path(tempfile.mkdtemp())
        self.files, self.mods, self.hits = {}, {}, []
        self.server = ThreadingHTTPServer(("127.0.0.1", 0), self._handler())
        self.base = f"http://127.0.0.1:{self.server.server_port}"
        threading.Thread(target=self.server.serve_forever, daemon=True).start()
        for row in BASE_MODS:
            self.add("Mod", *row)
        rng = random.Random(4)
        words = "Brass Velvet Midnight Harbor Neon Copper Ghost Static Marble Winter Union Ivory".split()
        for i in range(extra):
            hero = rng.choice(HEROES)
            self.add("Mod", 700001 + i, f"{rng.choice(words)} {rng.choice(words)} {hero[1]}", f"author{i%9}", "33295", hero[0], "1.0", rng.randrange(400), rng.randrange(90000), "show")
        for i in range(6):
            self.add("Sound", 97470 + i, f"Clicker on Killstreak {i+1}", "ellieiscute", "5895", None, "", i, 7, "show")
        # Two variants per release, as on the real Vatican Vindicta page.
        self.put(694568, 1852033, "vatican_vindicta_d16c0.zip", {"pak96_dir.vpk": {"models/heroes_staging/hornet/hornet.vmdl_c": b"old"}}, "1.2.2", "Camera Fix", 1792229082)
        self.put(694568, 1852032, "vatican_vindicta_noscope_e9966.zip", {"pak96_dir.vpk": {"models/heroes_staging/hornet/hornet.vmdl_c": b"old-ns"}}, "1.2.2", "Without the custom scope", 1792229079)
        self.put(730715, 1858937, "vindicta_cyan_dot_op.rar", {"scope/pak01_dir.vpk": {"materials/scope/hornet_scope.vtex_c": b"dot"}}, "", "Vindicta Scope Cyan Dot", 1792645076)
        self.put(650634, 1900001, "qol_lock.7z", {
            "Main/pak10_dir.vpk": {"panorama/layout/hud.vxml_c": b"a"},
            "Blue version/pak11_dir.vpk": {"panorama/styles/theme.vcss_c": b"blue"},
            "Red version/pak11_dir.vpk": {"panorama/styles/theme.vcss_c": b"red"}}, "4.1.1", "", 1797977000)
        for (model, mid), m in list(self.mods.items()):
            if not m["_aFiles"]:
                self.put(mid, 2000000 + mid % 100000, f"mod_{mid}.zip", {f"pak{mid%90+10}_dir.vpk": {f"models/heroes_staging/haze/{mid%7}.vmdl_c": str(mid).encode() * 50}}, "1.0", "", 1790000000 + mid, model=model)

    def add(self, model, mid, name, author, cat, sub, version, likes, views, vis):
        names = dict(CATS + HEROES + SCATS)
        plural = {"Mod": "mods", "Sound": "sounds"}[model]
        site = "https://gamebanana.com"
        media = {"_aMetadata": {"_sAudioUrl": "https://files.gamebanana.com/preview/sounds/x.mp3"}} if model == "Sound" else {"_aImages": [
            {"_sType": "screenshot", "_sBaseUrl": f"{self.base}/img/ss/{plural}", "_sFile": f"{mid}-{k}.jpg", "_sFile530": f"530-90_{mid}-{k}.jpg", "_hFile530": 298, "_wFile530": 530, "_sFile100": f"100-90_{mid}-{k}.jpg"} for k in range(3)]}
        m = {"_idRow": mid, "_sModelName": model, "_sSingularTitle": model, "_sName": name, "_sProfileUrl": f"{site}/{plural}/{mid}",
             "_tsDateAdded": 1770149407 + mid, "_tsDateModified": 1797977784, "_bHasFiles": True, "_aTags": [], "_aPreviewMedia": media,
             "_aSubmitter": {"_idRow": 1, "_sName": author, "_sProfileUrl": f"{site}/members/1", "_sAvatarUrl": f"{site}/a.png"},
             "_aGame": {"_idRow": 20948, "_sName": "Deadlock"},
             "_aRootCategory": {"_sName": names[cat], "_sProfileUrl": f"{site}/{plural}/cats/{cat}", "_sIconUrl": ""},
             "_sVersion": version, "_tsDateUpdated": 1797977815, "_bIsObsolete": False, "_sInitialVisibility": vis,
             "_bHasContentRatings": vis != "show", "_nLikeCount": likes, "_nViewCount": views}
        if sub:
            m["_aSubCategory"] = {"_sName": names[sub], "_sProfileUrl": f"{site}/mods/cats/{sub}"}
        m |= {"_aFiles": [], "_aArchivedFiles": [], "cats": {cat, sub}}
        self.mods[(model, mid)] = m

    def put(self, mid, fid, name, vpks, version, desc, added, model="Mod", archive_old=False, raw=None):
        folder = self.tmp / str(fid)
        for path, content in vpks.items():
            make_vpk(folder / path, content)
        (folder / "readme.txt").parent.mkdir(parents=True, exist_ok=True)
        (folder / "readme.txt").write_text("hello")
        out = self.tmp / name
        tops = sorted(p.name for p in folder.iterdir())
        if raw is not None:
            out.write_bytes(raw)
        elif name.endswith(".rar"):
            subprocess.run(["rar", "a", "-inul", str(out), *tops], cwd=folder, check=True)
        else:
            subprocess.run(["7z", "a", "-bd", str(out), *tops], cwd=folder, check=True, stdout=subprocess.DEVNULL)
        data = out.read_bytes(); out.unlink()
        self.files[fid] = (name, data)
        m = self.mods[(model, mid)]
        if archive_old:
            for f in m["_aFiles"]:
                f["_bIsArchived"] = True
            m["_aArchivedFiles"] += m["_aFiles"]; m["_aFiles"] = []
        f = {"_idRow": fid, "_sFile": name, "_nFilesize": len(data), "_tsDateAdded": added, "_nDownloadCount": 892,
             "_sDownloadUrl": f"{self.base}/dl/{fid}", "_sMd5Checksum": hashlib.md5(data).hexdigest(), "_sAnalysisState": "done",
             "_sAnalysisResult": "ok", "_sAvState": "done", "_sAvResult": "clean", "_bIsArchived": False, "_bHasContents": True, "_sDescription": desc}
        if version:
            f["_sVersion"] = version
        m["_aFiles"].append(f)

    def _handler(mock):
        class H(BaseHTTPRequestHandler):
            protocol_version = "HTTP/1.1"
            def log_message(self, *a): pass
            def reply(self, body, ctype="application/json", code=200, **headers):
                self.send_response(code); self.send_header("Content-Type", ctype); self.send_header("Content-Length", str(len(body)))
                for k, v in headers.items(): self.send_header(k, v)
                self.end_headers(); self.wfile.write(body)
            def do_GET(self):
                u = urlsplit(self.path); q = {k: v[0] for k, v in parse_qs(u.query).items()}; path = u.path
                mock.hits.append(self.path)
                if m := re.fullmatch(r"/dl/(\d+)", path):
                    return self.reply(b"", code=302, Location=f"/files/{m[1]}")
                if m := re.fullmatch(r"/files/(\d+)", path):
                    return self.reply(mock.files[int(m[1])][1], "application/octet-stream")
                if path.startswith("/img/"):
                    return self.reply(picture(path), "image/jpeg")
                path = path.removeprefix("/apiv11/")
                pub = lambda m: {k: v for k, v in m.items() if k not in ("cats", "_aFiles", "_aArchivedFiles")}
                def page(rows, per):
                    n = int(q.get("_nPage", 1)); cut = rows[(n - 1) * per : n * per]
                    return {"_aMetadata": {"_nRecordCount": len(rows), "_bIsComplete": n * per >= len(rows), "_nPerpage": per}, "_aRecords": [pub(r) for r in cut]}
                if m := re.fullmatch(r"(Mod|Sound)/Index", path):
                    rows = [r for (mo, _), r in mock.mods.items() if mo == m[1]]
                    if c := q.get("_aFilters[Generic_Category]"): rows = [r for r in rows if c in r["cats"]]
                    if c := q.get("_aFilters[Generic_Name]"): rows = [r for r in rows if c.split(",", 1)[1].lower() in r["_sName"].lower()]
                    if q.get("_sSort") == "Generic_MostLiked": rows.sort(key=lambda r: -r["_nLikeCount"])
                    out = page(rows, int(q["_nPerpage"]))
                elif path == "Util/Search/Results":
                    out = page([r for (mo, _), r in mock.mods.items() if mo == q["_sModelName"] and q["_sSearchString"].lower() in r["_sName"].lower()], 15)
                elif m := re.fullmatch(r"(Mod|Sound)/Categories", path):
                    rows = HEROES if "_idCategoryRow" in q else CATS if m[1] == "Mod" else SCATS
                    out = [{"_idRow": int(a), "_sName": b, "_nItemCount": 5, "_nCategoryCount": 0} for a, b in rows]
                elif (m := re.fullmatch(r"(Mod|Sound)/(\d+)/(ProfilePage|DownloadPage)", path)) and (r := mock.mods.get((m[1], int(m[2])))):
                    if m[3] == "DownloadPage":
                        out = {"_bIsTrashed": False, "_bIsWithheld": False, "_aFiles": r["_aFiles"], "_aArchivedFiles": r["_aArchivedFiles"], "_sLicense": "<a href=\"x\">CC</a>"}
                    else:
                        out = {k: v for k, v in pub(r).items() if k not in ("_aRootCategory", "_aSubCategory", "_sModelName")}
                        root, sub = r["_aRootCategory"], r.get("_aSubCategory")
                        out |= {"_aCategory": sub or root, "_aFiles": r["_aFiles"], "_sLicense": "<a href=\"x\">Creative Commons</a>",
                                "_sText": "<h2>What it does</h2>Custom vindicta scope (cyan dot, slightly less transparent scope lines).<br><br>Use it with <a href=\"https://gamebanana.com/mods/695118\">Cleaner Vindicta Scope</a>.<ul><li>First point</li><li>Second point</li></ul><img src=\"https://example.com/x.png\"><script>alert(1)</script>"}
                        if sub: out["_aSuperCategory"] = root
                else:
                    out = {"_sErrorCode": "NO_SUCH_RECORD", "_sErrorMessage": "This Mod doesn't exist"}
                self.reply(json.dumps(out).encode())
        return H


def picture(path):
    from PIL import Image, ImageDraw
    seed = int(hashlib.md5(path.split("_")[-1].encode()).hexdigest(), 16); r = random.Random(seed)
    img = Image.new("RGB", (530, 298), tuple(r.randrange(30, 120) for _ in range(3))); d = ImageDraw.Draw(img)
    for _ in range(7):
        x, y, s = r.randrange(530), r.randrange(298), r.randrange(40, 220)
        d.ellipse((x - s, y - s, x + s, y + s), fill=tuple(r.randrange(40, 230) for _ in range(3)))
    b = io.BytesIO(); img.save(b, "JPEG", quality=85); return b.getvalue()
