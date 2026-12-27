"""Colors, type and the style sheet. A bottle-green steel door with brass hardware."""

from __future__ import annotations

from pathlib import Path

from PySide6.QtCore import Qt
from PySide6.QtGui import QColor, QFont, QFontDatabase, QPalette
from PySide6.QtWidgets import QApplication

WELL = "#14241F"  # cut into the door: the strip, fields, image backing
DOOR = "#1D322C"  # window
RAISED = "#29433B"  # hover, selected, buttons
GROOVE = "#3A574D"  # lines
SAGE = "#A9BFB3"  # secondary text
BONE = "#EFE9D6"  # text
BRASS = "#E3B04B"  # the bolt, and the one main action on a page
BRASS_DARK = "#8F6A22"
RUST = "#F08A72"  # problems

TITLE = "Sofia Sans Extra Condensed"
BODY = "Sofia Sans"


def title_font(px: int, weight: int = 600) -> QFont:
    f = QFont(TITLE)
    f.setPixelSize(px)
    f.setWeight(QFont.Weight(weight))
    return f


def body_font(px: int = 15, weight: int = 400) -> QFont:
    f = QFont(BODY)
    f.setPixelSize(px)
    f.setWeight(QFont.Weight(weight))
    return f


QSS = f"""
* {{ outline: none; }}
QWidget {{ color: {BONE}; }}
QMainWindow, QDialog, QMessageBox, #page {{ background: {DOOR}; }}
QScrollArea, #plain {{ background: transparent; border: none; }}
QToolTip {{ background: {WELL}; color: {BONE}; border: 1px solid {GROOVE}; padding: 5px 7px; }}

QLabel#muted {{ color: {SAGE}; }}
QLabel#problem {{ color: {RUST}; }}
QLabel#title {{ font-family: "{TITLE}"; font-size: 34px; font-weight: 600; }}
QLabel#section {{ font-family: "{TITLE}"; font-size: 25px; font-weight: 600; }}
QLabel#code {{ background: {WELL}; padding: 10px 12px; border-radius: 3px; }}

#header {{ background: {DOOR}; border-bottom: 1px solid {GROOVE}; }}
#strip, #dock {{ background: {WELL}; }}
#dock {{ border-top: 1px solid {GROOVE}; }}
#line {{ background: {GROOVE}; }}

QPushButton {{
  background: {RAISED}; border: 1px solid {GROOVE}; border-radius: 4px;
  padding: 7px 15px 8px 15px; font-weight: 500;
}}
QPushButton:hover {{ background: #335248; border-color: {SAGE}; }}
QPushButton:pressed {{ background: {WELL}; }}
QPushButton:focus {{ border: 2px solid {BRASS}; padding: 6px 14px 7px 14px; }}
QPushButton:disabled {{ color: #78908A; background: transparent; border-color: {GROOVE}; }}
QPushButton#main {{ background: {BRASS}; border-color: {BRASS}; color: {WELL}; font-weight: 700; }}
QPushButton#main:hover {{ background: #F0C265; border-color: #F0C265; }}
QPushButton#main:pressed {{ background: #C99634; }}
QPushButton#main:focus {{ border: 2px solid {BONE}; }}
QPushButton#main:disabled {{ background: {RAISED}; border-color: {GROOVE}; color: #78908A; }}
QPushButton#link {{ background: transparent; border: 1px solid transparent; color: {BRASS}; padding: 3px 5px; text-align: left; }}
QPushButton#link:hover {{ text-decoration: underline; }}
QPushButton#link:focus {{ border: 1px solid {BRASS}; padding: 3px 5px; }}
QPushButton#nav {{
  background: transparent; border: none; border-radius: 0; color: {SAGE}; padding: 0 2px; margin: 0 13px;
  font-family: "{TITLE}"; font-size: 26px; font-weight: 600; border-bottom: 4px solid transparent; border-top: 4px solid transparent;
}}
QPushButton#nav:hover, QPushButton#nav:focus {{ color: {BONE}; }}
QPushButton#nav:focus {{ text-decoration: underline; }}
QPushButton#nav:checked {{ color: {BONE}; border-bottom-color: {BRASS}; }}

QLineEdit, QComboBox {{
  background: {WELL}; border: 1px solid {GROOVE}; border-radius: 4px; padding: 7px 11px; min-height: 20px;
  selection-background-color: {BRASS}; selection-color: {WELL};
}}
QLineEdit:hover, QComboBox:hover {{ border-color: {SAGE}; }}
QLineEdit:focus, QComboBox:focus {{ border: 2px solid {BRASS}; padding: 6px 10px; }}
QComboBox::drop-down {{ border: none; width: 26px; }}
QComboBox::down-arrow {{ image: url(@ASSETS@/down.svg); width: 12px; height: 12px; }}
QComboBox QAbstractItemView {{
  background: {WELL}; border: 1px solid {GROOVE}; selection-background-color: {RAISED}; selection-color: {BONE}; padding: 4px;
}}
QComboBox QAbstractItemView::item {{ min-height: 30px; padding-left: 6px; }}

QCheckBox, QRadioButton {{ spacing: 11px; padding: 5px 2px; }}
QCheckBox::indicator, QRadioButton::indicator {{ width: 18px; height: 18px; border: 1px solid {SAGE}; background: {WELL}; border-radius: 3px; }}
QCheckBox::indicator:checked {{ background: {BRASS}; border-color: {BRASS}; image: url(@ASSETS@/check.svg); }}
QRadioButton::indicator {{ border-radius: 10px; }}
QRadioButton::indicator:checked {{ background: qradialgradient(cx:0.5, cy:0.5, radius:0.5, fx:0.5, fy:0.5, stop:0 {BRASS}, stop:0.5 {BRASS}, stop:0.6 {WELL}, stop:1 {WELL}); border-color: {BRASS}; }}
QCheckBox:focus, QRadioButton:focus {{ color: {BRASS}; }}

QProgressBar {{ background: {DOOR}; border: none; border-radius: 3px; max-height: 6px; min-height: 6px; }}
QProgressBar::chunk {{ background: {BRASS}; border-radius: 3px; }}

QMenu {{ background: {WELL}; border: 1px solid {GROOVE}; padding: 5px; }}
QMenu::item {{ padding: 8px 26px 8px 14px; border-radius: 3px; }}
QMenu::item:selected {{ background: {RAISED}; }}
QMenu::item:disabled {{ color: #78908A; }}
QMenu::separator {{ height: 1px; background: {GROOVE}; margin: 5px 8px; }}

QListView {{ background: transparent; border: none; }}
QTextBrowser {{ background: transparent; border: none; }}

QScrollBar:vertical {{ background: transparent; width: 13px; margin: 0; }}
QScrollBar::handle:vertical {{ background: {GROOVE}; border-radius: 4px; min-height: 40px; margin: 2px 3px; }}
QScrollBar::handle:vertical:hover {{ background: {SAGE}; }}
QScrollBar::add-line, QScrollBar::sub-line, QScrollBar::add-page, QScrollBar::sub-page {{ background: none; border: none; height: 0; }}
QScrollBar:horizontal {{ background: transparent; height: 13px; }}
QScrollBar::handle:horizontal {{ background: {GROOVE}; border-radius: 4px; min-width: 40px; margin: 3px 2px; }}
"""


def apply(app: QApplication) -> None:
    assets = Path(__file__).resolve().parent.parent / "assets"
    for font in sorted((assets / "fonts").glob("*.ttf")):
        QFontDatabase.addApplicationFont(str(font))
    app.setStyle("Fusion")
    app.setFont(body_font())
    p = QPalette()
    for role, color in (
        (QPalette.Window, DOOR), (QPalette.WindowText, BONE), (QPalette.Base, WELL), (QPalette.AlternateBase, DOOR),
        (QPalette.Text, BONE), (QPalette.Button, RAISED), (QPalette.ButtonText, BONE), (QPalette.Highlight, BRASS),
        (QPalette.HighlightedText, WELL), (QPalette.Link, BRASS), (QPalette.LinkVisited, BRASS),
        (QPalette.ToolTipBase, WELL), (QPalette.ToolTipText, BONE), (QPalette.PlaceholderText, "#8AA398"),
    ):
        p.setColor(role, QColor(color))
    app.setPalette(p)
    app.setStyleSheet(QSS.replace("@ASSETS@", assets.as_posix()))
    app.setAttribute(Qt.AA_DontShowIconsInMenus, True)
