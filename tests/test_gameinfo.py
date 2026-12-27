import os
from pathlib import Path
import pytest
from deadbolt import gameinfo as g

RAW = (Path(__file__).parent / "gameinfo_sample.gi").read_bytes()
USER = RAW.decode()
MANAGED = """\t\t\tGame                citadel/addons
\t\t\tMod                 citadel
\t\t\tWrite               citadel
\t\t\tGame                citadel
\t\t\tWrite               core
\t\t\tMod                 core
\t\t\tGame                core
""".replace("\n", "\r\n")
assert MANAGED in USER


def with_lines(body: str) -> str:
    return USER.replace(MANAGED, body.replace("\n", "\r\n"))


def test_user_file_is_already_right():
    assert g.is_correct(USER)
    assert g.patch_text(USER) == USER


VARIANTS = {
    "stock two lines": "\t\t\tGame\t\t\t\tcitadel\n\t\t\tGame\t\t\t\tcore\n",
    "stock with mod and write": "\t\t\tMod                 citadel\n\t\t\tWrite               citadel\n\t\t\tGame                citadel\n\t\t\tWrite               core\n\t\t\tMod                 core\n\t\t\tGame                core\n",
    "addons after citadel": "\t\t\tGame                citadel\n\t\t\tGame                citadel/addons\n\t\t\tGame                core\n",
    "addons twice": "\t\t\tGame citadel/addons\n\t\t\tGame citadel/addons\n\t\t\tGame citadel\n\t\t\tGame core\n",
    "backslash and capitals": "\t\t\tgame                Citadel\\Addons\n\t\t\tGAME                citadel\n\t\t\tGame                core\n",
    "quoted": "\t\t\t\"Game\"\t\"citadel\"\n\t\t\t\"Game\"\t\"core\"\n",
    "wrong order": "\t\t\tGame                core\n\t\t\tMod                 core\n\t\t\tGame                citadel\n\t\t\tWrite               citadel\n",
    "nothing": "",
    "comment on the line": "\t\t\tGame                citadel // main\n\t\t\tGame                core\n",
}


@pytest.mark.parametrize("body", VARIANTS.values(), ids=VARIANTS.keys())
def test_gives_the_users_exact_lines(body):
    broken = with_lines(body)
    assert not g.is_correct(broken)
    assert g.patch_text(broken) == USER  # byte for byte, with tabs and CRLF
    assert g.patch_text(g.patch_text(broken)) == USER


def test_commented_line_does_not_count():
    broken = with_lines("\t\t\t// Game citadel/addons\n\t\t\tGame citadel\n\t\t\tGame core\n")
    fixed = g.patch_text(broken)
    assert g.is_correct(fixed) and "// Game citadel/addons" in fixed


def test_new_valve_paths_survive_and_addons_stays_first():
    broken = with_lines("\t\t\tGame citadel_base\n\t\t\tGame citadel\n\t\t\tGame citadel_shared\n\t\t\tGame core\n\t\t\tAddonRoot citadel_addons\n")
    fixed = g.patch_text(broken)
    got = [(e.key, e.value) for e in g.read_entries(fixed) if not e.key.startswith("Game_")]
    assert got == [("Game", "citadel/addons"), ("Game", "citadel_base"), ("Mod", "citadel"), ("Write", "citadel"),
                   ("Game", "citadel"), ("Game", "citadel_shared"), ("Write", "core"), ("Mod", "core"), ("Game", "core"),
                   ("AddonRoot", "citadel_addons")]


def test_everything_outside_the_block_is_untouched():
    fixed = g.patch_text(with_lines(VARIANTS["wrong order"]))
    cut = lambda t: (t[:t.index("SearchPaths\r\n")], t[t.index('"UserSettingsPathID"'):])
    assert cut(fixed) == cut(USER)


def test_unix_newlines_and_other_indent():
    t = with_lines(VARIANTS["stock two lines"]).replace("\r\n", "\n").replace("\t", "  ")
    fixed = g.patch_text(t)
    assert "\r" not in fixed and "\n      Game                citadel/addons\n      Mod                 citadel\n" in fixed


def test_mods_off_removes_only_the_addons_line():
    off = g.patch_text(USER, mods_on=False)
    assert off == USER.replace("\t\t\tGame                citadel/addons\r\n", "")
    assert g.patch_text(off, mods_on=False) == off
    assert g.patch_text(off) == USER


@pytest.mark.parametrize("bad", ["", "hello", '"GameInfo"\n{\n', '"GameInfo"\n{\n FileSystem\n {\n }\n}\n', USER[:900]])
def test_damaged_files_are_refused(bad, tmp_path):
    f = tmp_path / "gameinfo.gi"
    f.write_text(bad, newline="")
    with pytest.raises(g.GameInfoError):
        g.update_file(f, tmp_path / "b")
    assert f.read_bytes() == bad.encode()


def test_update_file_backup_mode_and_symlink(tmp_path):
    real = tmp_path / "real.gi"
    stock = with_lines(VARIANTS["stock two lines"]).encode()
    real.write_bytes(stock); os.chmod(real, 0o444)
    link = tmp_path / "gameinfo.gi"; link.symlink_to(real)
    r = g.update_file(link, tmp_path / "b")
    assert r.changed and real.read_bytes() == RAW and link.is_symlink()
    assert r.backup.read_bytes() == stock and real.stat().st_mode & 0o777 == 0o444
    assert not g.update_file(link, tmp_path / "b").changed
    assert not list(tmp_path.glob(".gameinfo-*"))
