"""Use the real window against the local API copy, and save pictures of it."""
import os, shutil, sys, tempfile, time
from pathlib import Path
here = Path(__file__).resolve().parent
sys.path[:0] = [str(here), str(here.parent)]
out = Path(sys.argv[1]); out.mkdir(parents=True, exist_ok=True)
home = Path(tempfile.mkdtemp())
os.environ.update(HOME=str(home), XDG_CONFIG_HOME=f"{home}/.config", XDG_DATA_HOME=f"{home}/.local/share", XDG_CACHE_HOME=f"{home}/.cache")
os.environ.pop("HTTPS_PROXY", None); os.environ.pop("https_proxy", None)
from conftest import make_vpk
from mockgb import Mock
mock = Mock(); os.environ["DEADBOLT_API_BASE"] = mock.base
game = home / ".local/share/Steam/steamapps/common/Deadlock/game/citadel"; game.mkdir(parents=True)
user = (here / "gameinfo_sample.gi").read_bytes()
stock = user
for ln in (b"Game                citadel/addons", b"Mod                 citadel", b"Write               citadel", b"Write               core", b"Mod                 core"):
    stock = stock.replace(b"\t\t\t" + ln + b"\r\n", b"")
assert stock != user
(game / "gameinfo.gi").write_bytes(stock)
make_vpk(game / "addons/pak03_dir.vpk", {"models/heroes_staging/hornet/hornet.vmdl_c": b"x" * 9000})

from PySide6.QtCore import QPoint, Qt, QTimer
from PySide6.QtTest import QTest
from PySide6.QtWidgets import QApplication, QDialog
from deadbolt.service import Service
from deadbolt.ui import theme
from deadbolt.ui.window import Window
import logging; logging.basicConfig(level=logging.WARNING)
errors = []
sys.excepthook = lambda *e: (errors.append(e), sys.__excepthook__(*e))
app = QApplication([]); theme.apply(app)
w = Window(Service()); w.show()

def until(test, what, secs=15):
    end = time.time() + secs
    while time.time() < end:
        app.processEvents()
        if test(): return
        time.sleep(0.01)
    raise SystemExit(f"TIMEOUT: {what}; dock={w.dock_text.text()!r}")
def settle(ms=350):
    end = time.time() + ms / 1000
    while time.time() < end: app.processEvents(); time.sleep(0.005)
n = 0
def shot(name, widget=None):
    global n; n += 1; settle(); (widget or w).grab().save(str(out / f"{n:02d}-{name}.png"))
def dialog(act, name=""):
    """Run act on the next modal dialog."""
    def go():
        d = app.activeModalWidget()
        if not isinstance(d, QDialog): QTimer.singleShot(50, go); return
        if name:
            global n; n += 1; d.grab().save(str(out / f"{n:02d}-{name}.png"))
        act(d)
    QTimer.singleShot(150, go)
def press(root, text):
    from PySide6.QtWidgets import QPushButton
    b = next(b for b in root.findChildren(QPushButton) if b.text() == text and b.isVisible() and b.isEnabled())
    QTest.mouseClick(b, Qt.LeftButton)
read = lambda: (game / "gameinfo.gi").read_bytes()
lib = lambda: w.service.library

# Start: the app repairs the stock file and finds the file that is already there.
settle(300)
assert read() == user, "start must write the lines"
assert [m.name for m in lib().mods] == ["pak03"]
shot("start")

# Each button writes the lines again after something breaks them.
for text in ("Update gameinfo.gi", "Update mods"):
    (game / "gameinfo.gi").write_bytes(stock); press(w.installed, text)
    assert read() == user, text
    until(lambda: not w._check_text, text)
    print(text, "->", w.dock_text.text())
# So does a change from another program, with no click.
(game / "gameinfo.gi").write_bytes(stock); until(lambda: read() == user, "watcher"); settle()
print("watcher ->", w.dock_text.text())
# The game writes a new file in place of the old one, as Steam does.
tmp = game / "new"; tmp.write_bytes(stock); os.replace(tmp, game / "gameinfo.gi"); until(lambda: read() == user, "watcher after replace")
tmp.write_bytes(stock); os.replace(tmp, game / "gameinfo.gi"); until(lambda: read() == user, "watcher after a second replace")

# Browse
w.show_page("browse"); until(lambda: w.browse.model.cards, "browse"); settle(900); shot("browse")
w.browse.search.setText("vindicta"); w.browse._enter(); until(lambda: w.browse.model.cards and "results" in w.browse.status.text(), "search"); settle(600)
assert all("indicta" in c.name for c in w.browse.model.cards)
w.browse.search.clear(); settle(700)
w.browse.category.setCurrentIndex(w.browse.category.findText("Skins")); w.browse._category_changed(); until(lambda: w.browse.hero.count() > 1, "heroes")
w.browse.hero.setCurrentIndex(w.browse.hero.findText("Vindicta")); w.browse.reload(); until(lambda: w.browse.model.cards, "hero"); settle(700)
assert {c.subcategory for c in w.browse.model.cards} == {"Vindicta"}; shot("vindicta")
bar = w.browse.grid.verticalScrollBar(); w.browse.hero.setCurrentIndex(0); w.browse.category.setCurrentIndex(0); w.browse._category_changed()
until(lambda: len(w.browse.model.cards) == 24, "page 1"); settle(300)
for _ in range(6): bar.setValue(bar.maximum()); settle(300)
assert len(w.browse.model.cards) == 69, len(w.browse.model.cards)
w.browse.kind.setCurrentIndex(1); w.browse._kind_changed(); until(lambda: w.browse.model.cards, "sounds"); shot("sounds")

# A mod page, then an install with two variants of one part.
w.browse.search.setText("https://gamebanana.com/mods/650634"); w.browse._enter()
until(lambda: w.browse.detail.page, "page"); settle(500); shot("mod-page")
dialog(lambda d: (d.checks[0].setChecked(False), d.checks[2].setChecked(True), press(d, "Install")), "variants")
press(w.browse.detail, "Install"); until(lambda: any(m.mod_id == 650634 for m in lib().mods), "install"); until(lambda: not w.jobs, "job end"); shot("installed-on-page")
qol = lib().by_source("Mod", 650634)[0]; assert len(qol.paks) == 2 and [p.name for p in qol.paks] == ["Main/pak10_dir.vpk", "Red version/pak11_dir.vpk"]

# "Install again" shows the options with the last choice marked, so the user can change it.
def change(d):
    assert [c.isChecked() for c in d.checks] == [False, True, True], [c.isChecked() for c in d.checks]
    d.checks[0].setChecked(True); d.checks[2].setChecked(False); press(d, "Install")
dialog(change, "change-option"); press(w.browse.detail, "Install again")
until(lambda: [p.name for p in lib().by_source("Mod", 650634)[0].paks] == ["Blue version/pak11_dir.vpk", "Main/pak10_dir.vpk"], "change option"); until(lambda: not w.jobs, "job end")
assert len(lib().by_source("Mod", 650634)) == 1; qol = lib().by_source("Mod", 650634)[0]

# Old variants, through a 1-Click link.
for fid in (1852032,):
    w.open_link(("Mod", 694568, fid)); until(lambda: lib().by_source("Mod", 694568), "1-click")
w.open_link(("Mod", 730715, 1858937)); until(lambda: lib().by_source("Mod", 730715), "1-click rar")
for i in (700001, 700008, 762263):
    page = w.service.gb.page("Mod", i); w.install(page.card, page.files[0])
until(lambda: len(lib().mods) == 7 and not w.jobs, "three installs"); w.show_page("installed"); settle(900); shot("list")
print("overlaps", w.overlaps)

# Three colors of one skin: keep both, then switch with one click.
mock.add("Mod", 691863, "Yamato remodel", "thiagolima13D", "33295", "33328", "RED", 415, 79903, "show")
for i, (fid, name) in enumerate(((1851504, "yamato_remodel_base_corlor.zip"), (1851505, "yamato_remodel_color_2_white.zip"), (1851502, "yamato_remodel_color_3_red_6aa60.rar"))):
    mock.put(691863, fid, name, {"pak20_dir.vpk": {"models/heroes_staging/yamato/yamato.vmdl_c": b"color%d" % i}}, "", "", 1792206026 + i)
w.open_mod("Mod", 691863); until(lambda: w.browse.detail.page, "yamato page"); settle(500); shot("yamato-page")
page = w.browse.detail.page
colors = lambda: lib().by_source("Mod", 691863)
for k, f in enumerate(page.files):
    if k: dialog(lambda d, k=k: press(d, "Keep both" if k == 1 else "Keep all"), f"keep-both-{k}")
    w.install(page.card, f); until(lambda: len(colors()) == k + 1 and not w.jobs, f"color {k}")
assert [m.enabled for m in colors()] == [False, False, True]
w.show_page("installed"); w.installed.filter.setText("yamato remodel"); settle(300)
QTest.mouseClick(w.installed.rows[1].switch, Qt.LeftButton); until(lambda: colors()[1].enabled, "switch color")
assert [m.enabled for m in colors()] == [False, True, False]; shot("yamato-colors"); print("switch ->", w.dock_text.text())
for m in colors(): lib().remove(m.id)
w.installed.filter.clear(); w.changed(); settle(300)

# The bolt of one mod, the menu order, and dragging.
row = w.installed.rows[2]; QTest.mouseClick(row.switch, Qt.LeftButton); until(lambda: not lib().mods[2].enabled, "toggle"); settle(300)
rows = w.installed.rows; first = lib().mods[0].id
g = rows[0].grip; QTest.mousePress(g, Qt.LeftButton, pos=QPoint(10, 20))
from PySide6.QtCore import QPointF
target = w.installed.rows[3]; y = target.mapToGlobal(QPoint(10, 70))
w.installed._drag(QPointF(y)); shot("drag"); QTest.mouseRelease(g, Qt.LeftButton, pos=QPoint(10, 20)); settle(300)
assert [m.id for m in lib().mods].index(first) == 3, "drag"
names = sorted(p.name for p in (game / "addons").glob("*.vpk")); assert names == [f"pak{i:02d}_dir.vpk" for i in range(1, len(names) + 1)], names

# New versions: one is clear, one is not.
mock.put(694568, 1955431, "vaticanvindicta.zip", {"pak96_dir.vpk": {"models/a.vmdl_c": b"new"}}, "1.2.3", "Fixed scope clicking noise", 1798289059, archive_old=True)
mock.put(694568, 1955432, "vaticanvindicta_-_noscope.zip", {"pak96_dir.vpk": {"models/a.vmdl_c": b"new-ns"}}, "1.2.3", "Without the custom scope", 1798289063)
mock.put(730715, 11, "red_dot.zip", {"pak01_dir.vpk": {"materials/r.vtex_c": b"r"}}, "2", "Red dot", 1798289063, archive_old=True)
mock.put(730715, 12, "green_dot.zip", {"pak01_dir.vpk": {"materials/r.vtex_c": b"g"}}, "2", "Green dot", 1798289064)
(game / "gameinfo.gi").write_bytes(stock)
press(w.installed, "Update mods"); assert read() == user
until(lambda: not w._check_text and w._batch is None, "update"); until(lambda: not w.jobs, "jobs"); shot("updated")
print("update ->", w.dock_text.text())
vat = lib().by_source("Mod", 694568)[0]; assert (vat.file_id, vat.version, vat.author, vat.subcategory) == (1955432, "1.2.3", "neoNote", "Vindicta"), vat
assert lib().thumb_path(vat)
dialog(lambda d: (d.radios[1].setChecked(True), press(d, "Install")), "choose-file"); press(w.installed, "Choose update")
until(lambda: lib().by_source("Mod", 730715)[0].file_id in (11, 12), "chosen update"); until(lambda: not w.jobs, "jobs")

# Master switch
QTest.mouseClick(w.installed.bolt, Qt.LeftButton); settle(300); assert b"citadel/addons" not in read(); shot("mods-off")
settle(1200); assert b"citadel/addons" not in read(), "the watcher must respect the off state"
press(w.installed, "Update gameinfo.gi"); assert read() == user and w.service.settings["mods_on"]
QTest.mouseClick(w.installed.bolt, Qt.LeftButton); settle(300); assert read() != user
press(w.installed, "Update mods"); assert read() == user; until(lambda: not w._check_text, "update after off")

# Details, identify, remove
from deadbolt.ui.installed import DetailsDialog
dialog(lambda d: d.accept(), "details"); DetailsDialog(w, qol).exec()
pak = next(m for m in lib().mods if m.name == "pak03")
dialog(lambda d: (d.field.setText("https://gamebanana.com/mods/652434"), press(d, "Link the page")), "link"); w.identify(pak)
until(lambda: pak.name == "Runescape Vindicta", "identify")
dialog(lambda d: press(d, "Remove"), "remove"); w.remove_mod(pak); assert pak not in lib().mods
w.show_page("settings"); shot("settings")
w.settings.findChildren(type(w.installed.scroll))[0].verticalScrollBar().setValue(9999); shot("settings-2")
w.resize(920, 600); w.show_page("installed"); shot("small"); w.show_page("browse"); shot("small-browse")

# Failures
page = w.service.gb.page("Mod", 700003); page.files[0].md5 = "1" * 32; w.install(page.card, page.files[0]); until(lambda: w._message[1], "bad checksum"); shot("problem")
mock.server.shutdown(); mock.server.server_close(); w._clear_message()
w.browse.setCurrentIndex(0); w.browse.reload(); until(lambda: w.browse.retry.isVisible(), "offline"); shot("offline")
w.show_page("installed"); press(w.installed, "Update mods"); until(lambda: not w._check_text, "offline update"); print("offline ->", w.dock_text.text())
w.close(); app.processEvents()
assert not errors, errors
print("ALL OK")
