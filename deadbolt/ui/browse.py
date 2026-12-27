"""Browse GameBanana, and the page of one mod."""

from __future__ import annotations

import html
import re

from PySide6.QtCore import QAbstractListModel, QModelIndex, QRect, QRectF, QSize, Qt, QTimer, QUrl, Signal
from PySide6.QtGui import QColor, QFontMetrics, QPainter, QPainterPath, QPen
from PySide6.QtWidgets import (QComboBox, QFrame, QLineEdit, QListView, QScrollArea, QStackedWidget, QStyle,
                               QStyledItemDelegate, QTextBrowser, QVBoxLayout, QWidget)

from ..gamebanana import SORTS, ModCard, ModFile, ModPage, Page, parse_link
from . import theme as t
from .installed import paint_no_image
from .widgets import Elided, button, clear, column, count_text, date_text, label, line, row, size_text

SKINS = 33295


class CardModel(QAbstractListModel):
    def __init__(self):
        super().__init__()
        self.cards: list[ModCard] = []

    def rowCount(self, _parent=QModelIndex()) -> int:
        return len(self.cards)

    def data(self, index, role=Qt.DisplayRole):
        if index.isValid() and index.row() < len(self.cards):
            card = self.cards[index.row()]
            if role == Qt.UserRole:
                return card
            if role in (Qt.DisplayRole, Qt.AccessibleTextRole):
                return f"{card.name} by {card.author}"
        return None

    def reset(self) -> None:
        self.beginResetModel()
        self.cards = []
        self.endResetModel()

    def extend(self, cards: list[ModCard]) -> None:
        have = {c.key for c in self.cards}
        cards = [c for c in cards if c.key not in have]
        if cards:
            self.beginInsertRows(QModelIndex(), len(self.cards), len(self.cards) + len(cards) - 1)
            self.cards += cards
            self.endInsertRows()


class CardDelegate(QStyledItemDelegate):
    PAD = 10
    TEXT = 74

    def __init__(self, window, view):
        super().__init__(view)
        self.window_, self.view = window, view

    def sizeHint(self, _o, _i) -> QSize:
        return self.view.gridSize()

    def paint(self, p: QPainter, option, index) -> None:
        card: ModCard = index.data(Qt.UserRole)
        if card is None:
            return
        p.save()
        p.setRenderHints(QPainter.Antialiasing | QPainter.SmoothPixmapTransform)
        r = option.rect.adjusted(self.PAD, self.PAD, -self.PAD, -self.PAD)
        pic = QRect(r.left(), r.top(), r.width(), round(r.width() * 9 / 16))
        path = QPainterPath()
        path.addRoundedRect(QRectF(pic), 4, 4)
        hover = bool(option.state & QStyle.State_MouseOver)
        focus = bool(option.state & QStyle.State_HasFocus)

        p.save()
        p.setClipPath(path)
        p.fillRect(pic, QColor(t.WELL))
        hidden = card.mature and not self.window_.service.settings["show_mature"]
        ratio = self.view.devicePixelRatio()
        pix = self.window_.images.get(card.thumb, pic.size() * ratio, hidden)
        if pix:
            p.drawPixmap(pic, pix)
        elif not card.thumb:
            paint_no_image(p, QRectF(pic), card.model == "Sound", card.id)
        if hidden:
            p.fillRect(pic, QColor(20, 36, 31, 120))
            p.setFont(t.body_font(14, 500))
            p.setPen(QColor(t.BONE))
            p.drawText(pic, Qt.AlignCenter, "Mature content")
        p.restore()

        if self.window_.is_installed(card):
            p.setFont(t.body_font(13, 700))
            w = QFontMetrics(p.font()).horizontalAdvance("Installed") + 16
            tag = QRect(pic.left(), pic.bottom() - 23, w, 24)
            p.setPen(Qt.NoPen)
            p.setBrush(QColor(t.BRASS))
            p.setClipPath(path)
            p.drawRect(tag)
            p.setPen(QColor(t.WELL))
            p.drawText(tag, Qt.AlignCenter, "Installed")
            p.setClipping(False)
        if hover or focus:
            p.setBrush(Qt.NoBrush)
            p.setPen(QPen(QColor(t.BRASS if focus else t.SAGE), 2))
            p.drawRoundedRect(QRectF(pic).adjusted(1, 1, -1, -1), 4, 4)

        # Name on up to two lines, then the author and the likes.
        p.setFont(t.title_font(20))
        fm = QFontMetrics(p.font())
        p.setPen(QColor(t.BONE))
        y = pic.bottom() + 7
        for text in _two_lines(card.name, fm, r.width()):
            p.drawText(QRect(r.left(), y, r.width(), 21), Qt.AlignLeft | Qt.AlignVCenter, text)
            y += 21
        p.setFont(t.body_font(13))
        fm = QFontMetrics(p.font())
        p.setPen(QColor(t.SAGE))
        likes = f"{count_text(card.likes)} likes" if card.likes != 1 else "1 like"
        lw = fm.horizontalAdvance(likes) if card.likes else 0
        foot = QRect(r.left(), y + 2, r.width(), 18)
        p.drawText(foot, Qt.AlignRight | Qt.AlignVCenter, likes if card.likes else "")
        p.drawText(foot.adjusted(0, 0, -lw - 10, 0), Qt.AlignLeft | Qt.AlignVCenter,
                   fm.elidedText(f"by {card.author}", Qt.ElideRight, r.width() - lw - 10))
        p.restore()


def _two_lines(text: str, fm: QFontMetrics, width: int) -> list[str]:
    if fm.horizontalAdvance(text) <= width:
        return [text]
    first, words = "", text.split(" ")
    while words and fm.horizontalAdvance(f"{first} {words[0]}".strip()) <= width:
        first = f"{first} {words.pop(0)}".strip()
    if not first:
        return [fm.elidedText(text, Qt.ElideRight, width)]
    return [first, fm.elidedText(" ".join(words), Qt.ElideRight, width)]


class Grid(QListView):
    near_end = Signal()

    def __init__(self, window, model: CardModel):
        super().__init__()
        self.setModel(model)
        self.setViewMode(QListView.IconMode)
        self.setResizeMode(QListView.Adjust)
        self.setMovement(QListView.Static)
        self.setUniformItemSizes(True)
        self.setMouseTracking(True)
        self.setSelectionMode(QListView.SingleSelection)
        self.setVerticalScrollMode(QListView.ScrollPerPixel)
        self.setVerticalScrollBarPolicy(Qt.ScrollBarAlwaysOn)
        self.setHorizontalScrollBarPolicy(Qt.ScrollBarAlwaysOff)
        self.setFrameShape(QFrame.NoFrame)
        self.verticalScrollBar().setSingleStep(36)
        self.setItemDelegate(CardDelegate(window, self))
        self.verticalScrollBar().valueChanged.connect(lambda _v: self.check_end())
        window.images.ready.connect(lambda _k: self.viewport().update())

    def resizeEvent(self, e) -> None:
        width = self.viewport().width() - 1
        columns = max(2, width // 250)
        w = width // columns
        size = QSize(w, round((w - 2 * CardDelegate.PAD) * 9 / 16) + CardDelegate.TEXT + 2 * CardDelegate.PAD)
        if size != self.gridSize():
            self.setGridSize(size)
        super().resizeEvent(e)
        QTimer.singleShot(0, self.check_end)

    def mouseMoveEvent(self, e) -> None:
        super().mouseMoveEvent(e)
        self.viewport().setCursor(Qt.PointingHandCursor if self.indexAt(e.position().toPoint()).isValid() else Qt.ArrowCursor)

    def check_end(self) -> None:
        bar = self.verticalScrollBar()
        if bar.value() >= bar.maximum() - 700:
            self.near_end.emit()


class BrowsePage(QStackedWidget):
    def __init__(self, window):
        super().__init__()
        self.window_ = window
        self.model = CardModel()
        self._page = 0
        self._last = True
        self._busy = False
        self._ask = 0  # number of the newest request, so that late replies are ignored
        self._started = False

        self.search = QLineEdit()
        self.search.setPlaceholderText("Search, or paste a GameBanana link")
        self.search.setClearButtonEnabled(True)
        self.search.returnPressed.connect(self._enter)
        self._typing = QTimer(self, singleShot=True, interval=450)
        self._typing.timeout.connect(self._enter)
        self.search.textEdited.connect(lambda _t: self._typing.start())
        self.search.textChanged.connect(lambda s: None if s else self._typing.start())

        self.kind = self._combo([("Mods", "Mod"), ("Sounds", "Sound")], self._kind_changed, "What to show")
        self.category = self._combo([("All categories", 0)], self._category_changed, "Category")
        self.hero = self._combo([("All heroes", 0)], lambda: self.reload(), "Hero")
        self.sort = self._combo(SORTS, lambda: self.reload(), "Order")
        self.hero.hide()
        tools = row(margins=(24, 18, 24, 6), spacing=10)
        tools.addWidget(self.search, 1)
        for w in (self.kind, self.category, self.hero, self.sort):
            tools.addWidget(w)

        self.grid = Grid(window, self.model)
        self.grid.clicked.connect(self._open_index)
        self.grid.activated.connect(self._open_index)
        self.grid.near_end.connect(self._more)
        self.status = label("", "muted", wrap=True)
        self.retry = button("Try again", self.reload)
        self.retry.hide()
        note = QWidget()
        note.setLayout(row(self.status, 12, self.retry, margins=(24, 4, 24, 6)))
        note.layout().setStretch(0, 1)
        self.note = note

        listing = QWidget()
        listing.setObjectName("page")
        body = column(tools, note)
        wrap = row(self.grid, margins=(14, 0, 2, 0))
        body.addLayout(wrap, 1)
        listing.setLayout(body)
        self.addWidget(listing)
        self.detail = ModView(window)
        self.detail.back.connect(lambda: self.setCurrentIndex(0))
        self.addWidget(self.detail)

    def _combo(self, items, changed, name: str) -> QComboBox:
        c = QComboBox()
        c.setAccessibleName(name)
        c.setMaxVisibleItems(18)
        c.setSizeAdjustPolicy(QComboBox.AdjustToContents)
        for text, value in items:
            c.addItem(text, value)
        c.activated.connect(lambda _i: changed())
        return c

    def start(self) -> None:
        if not self._started:
            self._started = True
            self._load_categories()
            self.reload()

    # Filters

    def _load_categories(self) -> None:
        model = self.kind.currentData()
        self.window_.runner.run(lambda: self.window_.service.gb.categories(model),
                                lambda rows: self._fill(self.category, "All categories", rows, model),
                                lambda _e: None)

    def _fill(self, combo: QComboBox, first: str, rows, model: str) -> None:
        if model != self.kind.currentData():
            return
        combo.clear()
        combo.addItem(first, 0)
        for value, text in rows:
            combo.addItem(text, value)

    def _kind_changed(self) -> None:
        self.category.clear()
        self.category.addItem("All categories", 0)
        self.hero.hide()
        self.hero.setCurrentIndex(0)
        self._load_categories()
        self.reload()

    def _category_changed(self) -> None:
        skins = self.kind.currentData() == "Mod" and self.category.currentData() == SKINS
        self.hero.setCurrentIndex(0)
        self.hero.setVisible(skins)
        if skins and self.hero.count() == 1:
            self.window_.runner.run(lambda: self.window_.service.gb.categories("Mod", SKINS),
                                    lambda rows: self._fill(self.hero, "All heroes", rows, "Mod"), lambda _e: None)
        self.reload()

    def _enter(self) -> None:
        self._typing.stop()
        if link := parse_link(self.search.text()):
            self.search.clear()
            self._typing.stop()
            self.window_.open_link(link)
        else:
            self.reload()

    # Results

    def reload(self) -> None:
        self._ask += 1
        self._page, self._last, self._busy = 0, False, False
        self.model.reset()
        self._more()

    def _more(self) -> None:
        if self._busy or self._last or not self._started:
            return
        self._busy = True
        ask, page = self._ask, self._page + 1
        model, sort = self.kind.currentData(), self.sort.currentData()
        category = (self.hero.currentData() if self.hero.isVisibleTo(self) else 0) or self.category.currentData() or 0
        query = self.search.text().strip()
        self.sort.setEnabled(not (query and not category))
        self.sort.setToolTip("" if self.sort.isEnabled() else "Search results are in order of best match")
        if page == 1:
            self._say("Loading")
        self.window_.runner.run(lambda: self.window_.service.gb.browse(model, page, sort, category, query),
                                lambda result: self._show(ask, page, result), lambda e: self._failed(ask, e))

    def _show(self, ask: int, page: int, result: Page) -> None:
        if ask != self._ask:
            return
        self._busy, self._page, self._last = False, page, result.last
        self.model.extend(result.cards)
        if self.model.cards:
            self._say(f"{result.total:,} results on GameBanana")
        else:
            self._say("GameBanana has no result for this search. Try a shorter word, or choose all categories.")
        if not self._last:
            QTimer.singleShot(0, self.grid.check_end)

    def _failed(self, ask: int, error: Exception) -> None:
        if ask == self._ask:
            self._busy, self._last = False, True
            self._say(str(error), retry=True)

    def _say(self, text: str, retry: bool = False) -> None:
        self.status.setObjectName("problem" if retry else "muted")
        self.status.style().polish(self.status)
        self.status.setText(text)
        self.retry.setVisible(retry)

    def _open_index(self, index) -> None:
        if card := index.data(Qt.UserRole):
            self.window_.open_mod(card.model, card.id, card)


class Gallery(QWidget):
    def __init__(self, window):
        super().__init__()
        self.window_ = window
        self.urls: list[str] = []
        self.at = 0
        self.mature = False
        self.model_, self.seed = "Mod", 0
        self.setMinimumHeight(200)
        self.setFocusPolicy(Qt.StrongFocus)
        window.images.ready.connect(self._ready)

    def _ready(self, key: str) -> None:
        if self.urls and self.urls[self.at] in key:
            self.update()

    def show_images(self, urls: list[str], card: ModCard) -> None:
        self.urls, self.at, self.mature = urls, 0, card.mature
        self.model_, self.seed = card.model, card.id
        self.setCursor(Qt.PointingHandCursor if len(urls) > 1 else Qt.ArrowCursor)
        self.setToolTip("Click for the next picture" if len(urls) > 1 else "")
        self.update()

    def hasHeightForWidth(self) -> bool:
        return True

    def heightForWidth(self, w: int) -> int:
        return min(round(w * 9 / 16), 520)

    def step(self, by: int) -> None:
        if self.urls:
            self.at = (self.at + by) % len(self.urls)
            self.update()

    def mousePressEvent(self, e) -> None:
        self.step(-1 if e.position().x() < self.width() * 0.3 else 1)

    def keyPressEvent(self, e) -> None:
        if e.key() in (Qt.Key_Left, Qt.Key_Right):
            self.step(1 if e.key() == Qt.Key_Right else -1)
        else:
            super().keyPressEvent(e)

    def paintEvent(self, _e) -> None:
        p = QPainter(self)
        p.setRenderHints(QPainter.Antialiasing | QPainter.SmoothPixmapTransform)
        path = QPainterPath()
        path.addRoundedRect(QRectF(self.rect()), 4, 4)
        p.setClipPath(path)
        p.fillRect(self.rect(), QColor(t.WELL))
        if not self.urls:
            paint_no_image(p, QRectF(self.rect()), self.model_ == "Sound", self.seed)
            return
        hidden = self.mature and not self.window_.service.settings["show_mature"]
        ratio = self.devicePixelRatio()
        pix = self.window_.images.get(self.urls[self.at], self.size() * ratio, hidden, cover=False)
        if pix:
            w, h = pix.width() / ratio, pix.height() / ratio
            p.drawPixmap(QRectF((self.width() - w) / 2, (self.height() - h) / 2, w, h), pix, QRectF(pix.rect()))
        if hidden:
            p.setFont(t.body_font(15, 500))
            p.setPen(QColor(t.BONE))
            p.drawText(self.rect(), Qt.AlignCenter, "Mature content. You can show it from Settings.")
        if len(self.urls) > 1:
            text = f"{self.at + 1} of {len(self.urls)}"
            p.setFont(t.body_font(13, 500))
            w = p.fontMetrics().horizontalAdvance(text) + 18
            tag = QRect(self.width() - w - 10, self.height() - 34, w, 24)
            p.setPen(Qt.NoPen)
            p.setBrush(QColor(20, 36, 31, 215))
            p.drawRoundedRect(tag, 3, 3)
            p.setPen(QColor(t.BONE))
            p.drawText(tag, Qt.AlignCenter, text)


def safe_html(raw: str) -> str:
    """Keep simple text formatting from a mod page. Drop pictures, scripts and styles."""
    raw = re.sub(r"(?is)<(script|style|iframe|object|svg|form)\b.*?(</\1\s*>|\Z)", "", raw)
    keep = {"b", "strong", "i", "em", "u", "s", "br", "p", "ul", "ol", "li", "h1", "h2", "h3", "h4", "blockquote", "code", "pre", "hr"}

    def tag(m: re.Match) -> str:
        close, name, attrs = m.group(1), m.group(2).lower(), m.group(3)
        if name == "a":
            if close:
                return "</a>"
            href = re.search(r"""href\s*=\s*["']?(https?://[^"'\s>]+)""", attrs, re.I)
            return f'<a href="{html.escape(html.unescape(href.group(1)))}">' if href else "<a>"
        if name in ("h1", "h2", "h3", "h4"):
            name = "h4"
        if name in ("div", "tr"):
            return "<br>" if close else ""
        return f"<{close}{name}>" if name in keep else ""

    return re.sub(r"(?s)<(/?)([a-zA-Z][a-zA-Z0-9]*)\b([^>]*)>|<!--.*?-->", lambda m: tag(m) if m.group(2) else "", raw)


class Text(QTextBrowser):
    """Description text that grows to its full height."""

    def __init__(self, window):
        super().__init__()
        self.setOpenLinks(False)
        self.setFrameShape(QFrame.NoFrame)
        self.setVerticalScrollBarPolicy(Qt.ScrollBarAlwaysOff)
        self.setHorizontalScrollBarPolicy(Qt.ScrollBarAlwaysOff)
        self.document().setDocumentMargin(0)
        self.document().setDefaultStyleSheet(f"a {{ color: {t.BRASS}; }} h4 {{ font-size: 18px; font-weight: 600; }}")
        self.anchorClicked.connect(lambda url: self._link(window, url))
        self.document().documentLayout().documentSizeChanged.connect(lambda s: self.setFixedHeight(round(s.height()) + 6))

    @staticmethod
    def _link(window, url: QUrl) -> None:
        if link := parse_link(url.toString()):
            window.open_mod(link[0], link[1])
        else:
            window.open_external(url.toString())

    def loadResource(self, _kind, _url):
        return None  # never load anything from the network

    def wheelEvent(self, e) -> None:
        e.ignore()


class ModView(QWidget):
    back = Signal()

    def __init__(self, window):
        super().__init__()
        self.window_ = window
        self.setObjectName("page")
        self.page: ModPage | None = None
        self._ask = 0

        self.title = label("", "title", wrap=True)
        self.byline = label("", "muted", wrap=True)
        self.stats = label("", "muted", wrap=True)
        self.gallery = Gallery(window)
        self.text = Text(window)
        self.files = QVBoxLayout()
        self.files.setSpacing(0)

        left = QWidget()
        left.setObjectName("plain")
        left.setLayout(column(self.gallery, 20, self.text, None, margins=(24, 4, 20, 30)))
        self.scroll = QScrollArea()
        self.scroll.setWidgetResizable(True)
        self.scroll.setHorizontalScrollBarPolicy(Qt.ScrollBarAlwaysOff)
        self.scroll.setWidget(left)

        right = QWidget()
        right.setObjectName("plain")
        self.web = button("Open in the web browser", self._web, "link")
        right.setLayout(column(self.title, 3, self.byline, 2, self.stats, 4, row(self.web, None), 18,
                               label("Files", "section"), 4, self.files, None, margins=(6, 0, 20, 24)))
        side = QScrollArea()
        side.setWidgetResizable(True)
        side.setHorizontalScrollBarPolicy(Qt.ScrollBarAlwaysOff)
        side.setWidget(right)
        side.setFixedWidth(400)

        top = row(button("Back to the list", self.back.emit), None, margins=(24, 16, 24, 14))
        body = row()
        body.addWidget(self.scroll, 1)
        body.addWidget(side)
        outer = column(top)
        outer.addLayout(body, 1)
        self.setLayout(outer)

    def _web(self) -> None:
        if self.page:
            self.window_.open_external(self.page.card.url)

    def load(self, model: str, mod_id: int, card: ModCard | None = None) -> None:
        self._ask += 1
        ask = self._ask
        self.page = None
        self.title.setText(card.name if card else "Loading")
        self.byline.setText(f"by {card.author}" if card else "")
        self.stats.setText("")
        self.web.setEnabled(False)
        self.text.setHtml("")
        clear(self.files)
        self.files.addWidget(label("Loading the files", "muted"))
        self.gallery.show_images([card.thumb] if card and card.thumb else [],
                                 card or ModCard(model, mod_id, "", "", "", "", "", "", 0, 0, 0, 0, False, ""))
        self.scroll.verticalScrollBar().setValue(0)
        self.window_.runner.run(lambda: self.window_.service.gb.page(model, mod_id),
                                lambda page: self._show(page) if ask == self._ask else None,
                                lambda e: self._failed(e) if ask == self._ask else None)

    def _failed(self, error: Exception) -> None:
        if self.title.text() == "Loading":
            self.title.setText("The page did not load")
        clear(self.files)
        self.files.addWidget(label(str(error), "problem", wrap=True))

    def _show(self, page: ModPage) -> None:
        self.page = page
        c = page.card
        self.title.setText(c.name)
        about = c.subcategory or c.category
        self.byline.setText(f"{about} by {c.author}" if about else f"by {c.author}")
        when = f"Updated {date_text(c.updated)}" if c.updated > c.added else f"Added {date_text(c.added)}"
        self.stats.setText(f"{when}, {c.likes:,} likes, {c.views:,} views")
        self.web.setEnabled(True)
        self.text.setHtml(safe_html(page.text) or "The author wrote no description.")
        if page.images != self.gallery.urls:
            self.gallery.show_images(page.images, c)
        self.show_files()

    def show_files(self) -> None:
        """Draw the file list again, for example after an install."""
        if not self.page:
            return
        clear(self.files)
        current = [f for f in self.page.files if not f.archived]
        lib = self.window_.service.library
        have = {m.file_id: m for m in (lib.by_source(*self.page.card.key) if lib else [])}
        for f in sorted(current, key=lambda f: -f.added):
            self.files.addWidget(self._file(f, f.id in have))
        if not current:
            self.files.addWidget(label("This page has no files to download.", "muted", wrap=True))

    def _file(self, f: ModFile, installed: bool) -> QWidget:
        w = QWidget()
        name = Elided(f.description or f.name)
        name.setFont(t.body_font(15, 600))
        box = column(line(), 11, name, 2)
        if f.description:
            sub = Elided(f.name)
            sub.setObjectName("muted")
            box.addWidget(sub)
        facts = [f"Version {f.version}" if f.version else "", size_text(f.size), date_text(f.added), f"{f.downloads:,} downloads"]
        box.addWidget(label(", ".join(x for x in facts if x), "muted", wrap=True))
        if not f.clean:
            box.addWidget(label("GameBanana's virus check did not pass this file.", "problem", wrap=True))
        busy = self.window_.is_downloading(f.id)
        b = button("Downloading" if busy else "Install again" if installed else "Install",
                   lambda: self.window_.install(self.page.card, f), "" if installed else "main")
        b.setEnabled(not busy and self.window_.service.library is not None)
        b.setAccessibleName(f"Install {f.description or f.name}")
        tail = row(b, None)
        if installed:
            tail.insertWidget(1, label("Installed", "muted"))
            tail.insertSpacing(1, 12)
        box.addSpacing(8)
        box.addLayout(tail)
        box.addSpacing(14)
        w.setLayout(box)
        return w
