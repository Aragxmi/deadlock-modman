import json, os, shutil
from pathlib import Path
import pytest
from conftest import make_vpk
from mockgb import Mock
from deadbolt import desktop, gamebanana as gb, library as L, steam
from deadbolt.archive import ArchiveError, extract_vpks
from deadbolt.config import Settings
from deadbolt.service import Service


@pytest.fixture
def mock(monkeypatch):
    m = Mock(extra=60)
    monkeypatch.setenv("DEADBOLT_API_BASE", m.base)
    monkeypatch.delenv("HTTPS_PROXY", raising=False)
    yield m
    m.server.shutdown()


@pytest.fixture
def svc(mock, game):
    return Service()


def names(svc):
    return sorted(p.name for p in svc.library.addons.glob("*.vpk"))


def content(svc, mod):
    return [p.files(svc.library.addons)[0][0].read_bytes() for p in mod.paks]


def get(svc, mid, fid=None, model="Mod", chosen=None, replace=None):
    page = svc.gb.page(model, mid)
    file = next(f for f in page.files if fid in (None, f.id))
    pkg = svc.fetch(page.card, file)
    return svc.install(pkg, chosen if chosen is not None else svc.choice_for(pkg) or svc.suggested(pkg), replace)


# Steam

def test_finds_game_in_second_library(home, tmp_path):
    lib = tmp_path / "big drive" / "SteamLibrary"
    g = lib / "steamapps/common/Deadlock/game/citadel"; g.mkdir(parents=True); (g / "gameinfo.gi").write_text("x")
    root = home / ".local/share/Steam/steamapps"; root.mkdir(parents=True)
    (root / "libraryfolders.vdf").write_text('"libraryfolders"\n{\n "0"\n {\n "path" "%s"\n }\n "1"\n {\n  "path"\t\t"%s"\n }\n}\n' % (home / ".local/share/Steam", lib))
    assert steam.find_game() == g


@pytest.mark.parametrize("sub", ["", "game", "game/citadel", "game/citadel/addons", "game/citadel/gameinfo.gi"])
def test_accepts_any_folder_of_the_game(game, sub):
    (game / "addons").mkdir()
    assert steam.normalize(game.parent.parent / sub) == game


# Links

@pytest.mark.parametrize("text,want", [
    ("https://gamebanana.com/mods/694568", ("Mod", 694568, 0)),
    ("gamebanana.com/sounds/97479#comments", ("Sound", 97479, 0)),
    ("deadlock-mod-manager:https://gamebanana.com/mmdl/1955431,Mod,694568", ("Mod", 694568, 1955431)),
    ("deadlock-mod-manager://https//gamebanana.com/mmdl/1955431,Mod,694568", None),
    ("deadlock-mod-manager:https://evil.example/mmdl/1,Mod,2", None),
    ("https://gamebanana.com.evil.example/mods/1", None),
    ("vindicta", None),
])
def test_links(text, want):
    assert gb.parse_link(text) == want


# Browse

def test_browse_search_filter_and_paging(svc):
    first = svc.gb.browse("Mod")
    assert len(first.cards) == 24 and not first.last and first.total == 69
    assert svc.gb.browse("Mod", page=3).last
    c = first.cards[0]
    assert (c.name, c.author, c.category, c.version) == ("QOL Lock [INSTANT SAVE/LOAD UPDATE]", "civo", "Quality of Life/Fixes", "4.1.1")
    assert next(x for x in first.cards if x.id == 689161).mature
    assert {x.subcategory for x in svc.gb.browse("Mod", category=33324, query="scope").cards} == {"Vindicta"}
    assert [x.id for x in svc.gb.browse("Mod", query="runescape").cards] == [652434]
    assert svc.gb.browse("Sound").cards[0].thumb == ""
    with pytest.raises(gb.GameBananaError, match="no longer exists"):
        svc.gb.page("Mod", 5)


# Install

def test_install_repairs_gameinfo_and_saves_metadata(svc, game):
    user = (game / "gameinfo.gi").read_bytes()
    stock = user.replace(b"\t\t\tGame                citadel/addons\r\n", b"")
    (game / "gameinfo.gi").write_bytes(stock)
    mod = get(svc, 730715)  # a .rar with a folder inside
    assert names(svc) == ["pak01_dir.vpk"] and (game / "gameinfo.gi").read_bytes() == user
    again = L.Library(game).mods[0]
    assert (again.name, again.author, again.category, again.subcategory, again.file_id, again.file_name) == \
        ("Custom Vindicta scope (cyan dot)", "vveil", "Skins", "Vindicta", 1858937, "vindicta_cyan_dot_op.rar")
    assert again.paks[0].name == "scope/pak01_dir.vpk" and L.Library(game).thumb_path(again)
    assert not list((game / "addons/disabled").glob("*")) and mod.id == again.id


def test_variants_are_offered_and_only_one_is_suggested(svc):
    page = svc.gb.page("Mod", 650634)
    pkg = svc.fetch(page.card, page.files[0])
    assert [s.name for s in pkg.sets] == ["Blue version/pak11_dir.vpk", "Main/pak10_dir.vpk", "Red version/pak11_dir.vpk"]
    assert svc.choice_for(pkg) is None and svc.suggested(pkg) == [0, 1]
    mod = svc.install(pkg, [1, 2])
    assert mod.slots == [1, 2] and names(svc) == ["pak01_dir.vpk", "pak02_dir.vpk"]
    assert not list(Path(os.environ["XDG_CACHE_HOME"]).glob("deadbolt/work/*"))


def test_order_toggle_remove(svc):
    a, b, c = (get(svc, i) for i in (700001, 700002, 700003))
    data = {m.id: content(svc, m) for m in (a, b, c)}
    svc.library.reorder([c.id, a.id, b.id])
    assert [m.slots for m in (c, a, b)] == [[1], [2], [3]]
    svc.library.set_enabled(a.id, False)
    assert b.slots == [2] and names(svc) == ["pak01_dir.vpk", "pak02_dir.vpk"]
    svc.library.set_enabled(a.id, True)
    assert [m.id for m in svc.library.mods] == [c.id, a.id, b.id] and a.slots == [2]
    assert {m.id: content(svc, m) for m in (a, b, c)} == data
    svc.library.remove(c.id)
    assert a.slots == [1] and b.slots == [2] and names(svc) == ["pak01_dir.vpk", "pak02_dir.vpk"]


def test_adopts_existing_files_and_can_identify_them(svc, game):
    make_vpk(game / "addons/pak03_dir.vpk", {"models/heroes_staging/haze/haze.vmdl_c": b"x"})
    make_vpk(game / "addons/pak07_dir.vpk", {"sounds/a.vsnd_c": b"y" * 9}, archive=0)
    make_vpk(game / "addons/My Skin.vpk", {"materials/a.vmat_c": b"z"})
    make_vpk(game / "addons/PAK09_DIR.VPK", {"materials/b.vmat_c": b"zz"})
    assert svc.library.scan() and not svc.library.scan()
    got = {m.name: (m.enabled, m.known) for m in svc.library.mods}
    assert got == {"pak03": (True, False), "pak07": (True, False), "PAK09": (True, False), "My Skin": (False, False)}
    new = get(svc, 700001)
    assert names(svc) == ["My Skin.vpk", "pak01_dir.vpk", "pak02_000.vpk", "pak02_dir.vpk", "pak03_dir.vpk", "pak04_dir.vpk"] or \
        names(svc) == ["pak01_dir.vpk", "pak02_000.vpk", "pak02_dir.vpk", "pak03_dir.vpk", "pak04_dir.vpk"]
    assert new.slots == [4]
    skin = next(m for m in svc.library.mods if m.name == "My Skin")
    svc.library.set_enabled(skin.id, True)
    assert not (game / "addons/My Skin.vpk").exists() and skin.slots
    svc.library.identify(skin.id, svc.gb.page("Mod", 652434).card)
    assert L.Library(game).get(skin.id).name == "Runescape Vindicta"


def test_metadata_follows_files_renamed_by_hand(svc, game):
    a, b = get(svc, 700001), get(svc, 700002)
    ad = game / "addons"
    (ad / "pak01_dir.vpk").rename(ad / "x"); (ad / "pak02_dir.vpk").rename(ad / "pak01_dir.vpk"); (ad / "x").rename(ad / "pak44_dir.vpk")
    svc.library.scan()
    assert {m.name for m in svc.library.mods} == {a.name, b.name} and a.slots == [44] and b.slots == [1]
    (ad / "pak44_dir.vpk").unlink()
    svc.library.scan()
    assert a.missing and not b.missing
    get(svc, 700001, replace=a)
    assert not a.missing and len(svc.library.mods) == 2


@pytest.mark.parametrize("stop_at", range(1, 7))
def test_interrupted_rename_is_undone(svc, game, monkeypatch, stop_at):
    a, b, c = (get(svc, i) for i in (700001, 700002, 700003))
    data = {m.id: content(svc, m) for m in (a, b, c)}
    real, n = os.rename, 0

    class Killed(BaseException): pass

    def rename(x, y):
        nonlocal n
        n += 1
        if n == stop_at: raise Killed
        real(x, y)
    monkeypatch.setattr(L.os, "rename", rename)
    with pytest.raises(Killed):
        svc.library.reorder([c.id, b.id, a.id]) if stop_at < 5 else svc.library.reorder([c.id, a.id, b.id])
    monkeypatch.setattr(L.os, "rename", real)
    fresh = L.Library(game); fresh.scan()
    assert names(svc) == ["pak01_dir.vpk", "pak02_dir.vpk", "pak03_dir.vpk"] and not list(game.glob("addons/.deadbolt*"))
    svc.library = fresh
    assert {m.id: content(svc, m) for m in fresh.mods} == data and not any(m.missing for m in fresh.mods)


def test_overlaps(svc):
    a, b = get(svc, 700001), get(svc, 700008)  # both replace haze/2.vmdl_c
    assert svc.library.overlaps() == {b.id: [(a.id, 1)]}


# Updates

def test_update_keeps_variant_place_and_state(svc, mock):
    other = get(svc, 700001)
    ns = get(svc, 694568, 1852032)
    svc.library.reorder([ns.id, other.id]); svc.library.set_enabled(ns.id, False)
    assert svc.find_updates().updates == []
    mock.put(694568, 1955431, "vaticanvindicta.zip", {"pak96_dir.vpk": {"models/a.vmdl_c": b"new"}}, "1.2.3", "Fixed scope clicking noise", 1798289059, archive_old=True)
    mock.put(694568, 1955432, "vaticanvindicta_-_noscope.zip", {"pak96_dir.vpk": {"models/a.vmdl_c": b"new-ns"}}, "1.2.3", "Without the custom scope", 1798289063)
    (u,) = svc.find_updates().updates
    assert u.pick.id == 1955432 and len(u.options) == 2
    pkg = svc.fetch(svc.gb.page("Mod", 694568).card, u.pick)
    svc.install(pkg, svc.choice_for(pkg, ns), replace=ns)
    assert (ns.version, ns.file_id, ns.enabled) == ("1.2.3", 1955432, False)
    assert [m.id for m in svc.library.mods] == [ns.id, other.id] and b"new-ns" in content(svc, ns)[0]
    assert len(list(svc.library.addons.glob("disabled/*"))) == 1 and svc.find_updates().updates == []


def test_unclear_update_asks(svc, mock):
    get(svc, 694568, 1852033)  # its description was "Camera Fix"
    mock.put(694568, 1, "red.zip", {"pak96_dir.vpk": {"models/a.vmdl_c": b"1"}}, "2", "Red", 1798289059, archive_old=True)
    mock.put(694568, 2, "blue.zip", {"pak96_dir.vpk": {"models/a.vmdl_c": b"2"}}, "2", "Blue", 1798289063)
    (u,) = svc.find_updates().updates
    assert u.pick is None and len(u.options) == 2


# Bad downloads

def test_bad_downloads_change_nothing(svc, mock, tmp_path):
    before = svc.library.mods[:]
    card = svc.gb.page("Mod", 700001)
    card.files[0].md5 = "0" * 32
    with pytest.raises(gb.GameBananaError, match="checksum"):
        svc.fetch(card.card, card.files[0])
    for name, body, want in (("a.zip", b"not a zip", "damaged"), ("b.vpk", b"not a vpk" * 9, "not a VPK")):
        f = tmp_path / name; f.write_bytes(body)
        with pytest.raises(ArchiveError, match=want):
            svc.open_local(f)
    mock.put(700002, 77, "cfg.zip", {}, "", "", 1)
    f = next(f for f in svc.gb.page("Mod", 700002).files if f.id == 77)
    with pytest.raises(ArchiveError, match="no .vpk"):
        svc.fetch(card.card, f)
    assert svc.library.mods == before and names(svc) == []


def test_archive_cannot_write_outside_or_follow_links(tmp_path):
    import zipfile
    z = tmp_path / "evil.zip"; good = make_vpk(tmp_path / "ok_dir.vpk", {"a/b.txt": b"1"})
    with zipfile.ZipFile(z, "w") as f:
        f.write(good, "../../../escape_dir.vpk"); f.write(good, "fine_dir.vpk")
        link = zipfile.ZipInfo("link_dir.vpk"); link.external_attr = 0o120777 << 16; f.writestr(link, "/etc/passwd")
    work = tmp_path / "x/y/w"; work.mkdir(parents=True)
    try:
        sets = extract_vpks(z, z.name, work)
        assert all(str(s.main.resolve()).startswith(str(work)) for s in sets)
    except ArchiveError:
        pass
    assert not list(tmp_path.glob("**/../escape*")) and not (tmp_path / "escape_dir.vpk").exists() and not (tmp_path / "x/escape_dir.vpk").exists()


def test_damaged_list_is_kept_and_backup_used(svc, game, home):
    a = get(svc, 700001); get(svc, 700002)
    db = svc.library.db; db.write_text("{ broken")
    lib = L.Library(game); lib.scan()
    assert a.id in [m.id for m in lib.mods] and list(db.parent.glob("library-damaged-*"))


def test_limit(svc, game):
    for i in range(1, 100):
        make_vpk(game / f"addons/pak{i:02d}_dir.vpk", {f"a/{i}.txt": b"%d" % i})
    svc.library.scan()
    with pytest.raises(L.LibraryError, match="99"):
        get(svc, 700001)
    assert len(names(svc)) == 99 and len(svc.library.mods) == 99


# Desktop

def test_one_click_registration(home, monkeypatch):
    monkeypatch.setenv("APPIMAGE", "/home/ko ko/100% apps/Deadbolt.AppImage")
    apps = home / ".local/share/applications"
    desktop.set_one_click(True)
    text = (apps / "deadbolt.desktop").read_text()
    assert 'Exec="/home/ko ko/100%% apps/Deadbolt.AppImage" %u' in text and "x-scheme-handler/deadlock-mod-manager;" in text
    assert desktop.one_click_active()
    os.system(f"desktop-file-validate '{apps / 'deadbolt.desktop'}'") == 0
    desktop.set_one_click(False)
    assert not desktop.one_click_active()
    assert desktop.launch_option() == "'/home/ko ko/100% apps/Deadbolt.AppImage' --fix; %command%"


# Several options on one page. The file names come from the real Yamato remodel page.

YAMATO = [(1851504, "yamato_remodel_base_corlor.zip"), (1851505, "yamato_remodel_color_2_white.zip"),
          (1851502, "yamato_remodel_color_3_red_6aa60.rar")]


@pytest.fixture
def yamato(mock):
    mock.add("Mod", 691863, "Yamato remodel", "thiagolima13D", "33295", "33328", "RED", 415, 79903, "show")
    for i, (fid, name) in enumerate(YAMATO):
        mock.put(691863, fid, name, {"pak20_dir.vpk": {"models/heroes_staging/yamato/yamato.vmdl_c": b"color%d" % i}}, "", "", 1792206026 + i)


def test_colors_switch_and_are_told_apart(svc, yamato):
    base, white, red = (get(svc, 691863, fid) for fid, _ in YAMATO)
    assert [m.enabled for m in (base, white, red)] == [False, False, True]  # the newest install is on
    assert red.slots == [1] and names(svc) == ["pak01_dir.vpk"] and b"color2" in content(svc, red)[0]
    assert [m.option for m in (base, white, red)] == [n for _, n in YAMATO]
    assert {m.version for m in (base, white, red)} == {""}  # "RED" is not a version
    assert svc.library.set_enabled(white.id, True) == [red]
    assert [m.enabled for m in (base, white, red)] == [False, True, False]
    assert b"color1" in (svc.library.addons / "pak01_dir.vpk").read_bytes()


def test_each_color_updates_to_the_same_color(svc, mock, yamato):
    mods = [get(svc, 691863, fid) for fid, _ in YAMATO]
    for n, new in enumerate(("yamato_remodel_base_corlor_1b2c3.zip", "yamato_remodel_color_2_white_9f8e7.zip", "yamato_remodel_color_3_red_0a1b2.rar")):
        mock.put(691863, 10 + n, new, {"pak20_dir.vpk": {"models/heroes_staging/yamato/yamato.vmdl_c": b"new%d" % n}}, "", "", 1799000000 + n, archive_old=n == 0)
    assert {u.mod.id: u.pick.id for u in svc.find_updates().updates} == {m.id: 10 + i for i, m in enumerate(mods)}


def test_options_that_change_different_files_stay_on_together(svc, mock, yamato):
    mock.put(691863, 5, "yamato_sword_only.zip", {"pak20_dir.vpk": {"models/heroes_staging/yamato/sword.vmdl_c": b"s"}}, "", "", 1792206040)
    skin, sword = get(svc, 691863, 1851504), get(svc, 691863, 5)
    assert skin.enabled and sword.enabled and names(svc) == ["pak01_dir.vpk", "pak02_dir.vpk"]


def test_last_choice_is_known_when_options_share_a_file_name(svc, mock):
    mod = get(svc, 650634, chosen=[1, 2])  # Main and Red; Blue has the same file name as Red
    page = svc.gb.page("Mod", 650634)
    pkg = svc.fetch(page.card, page.files[0])
    assert [pkg.sets[i].name for i in svc.choice_for(pkg, mod)] == ["Main/pak10_dir.vpk", "Red version/pak11_dir.vpk"]
    pkg.discard()


def test_same_name_never_overwrites_another_mod(svc, mock, game):
    """Every download here is named pak20_dir.vpk, and so is a file that is already in the folder."""
    make_vpk(game / "addons/pak20_dir.vpk", {"a/old.txt": b"old"})
    svc.library.scan()
    old = svc.library.mods[0]
    for i in (700010, 700011):
        mock.put(i, i + 5, f"same{i}.zip", {"pak20_dir.vpk": {f"b/{i}.txt": str(i).encode()}}, "", "", 1799000000, archive_old=True)
    a, b = get(svc, 700010), get(svc, 700011)
    assert names(svc) == ["pak01_dir.vpk", "pak02_dir.vpk", "pak03_dir.vpk"]
    saved = {m.id: (m.paks[0].stem, m.paks[0].name) for m in L.Library(game).mods}
    assert saved[old.id] == ("pak01", "pak20_dir.vpk")
    assert [saved[m.id][0] for m in (a, b)] == ["pak02", "pak03"]
    assert b"old" in content(svc, old)[0] and content(svc, a) != content(svc, b)
