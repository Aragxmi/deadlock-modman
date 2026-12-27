"""Run slow work on other threads and bring the result back to the interface."""

from __future__ import annotations

import hashlib
import logging
from collections.abc import Callable
from pathlib import Path

from PySide6.QtCore import QObject, QRunnable, QSize, Qt, QThreadPool, Signal, Slot
from PySide6.QtGui import QImage, QImageReader, QPixmap, QPixmapCache

from ..library import image_cache

log = logging.getLogger("deadbolt")


class _Signals(QObject):
    done = Signal(object)
    failed = Signal(object)
    progress = Signal(object, object)
    finished = Signal()


class _Job(QRunnable):
    def __init__(self, fn: Callable):
        super().__init__()
        self.fn = fn
        self.signals = _Signals()
        self.setAutoDelete(False)

    def run(self) -> None:
        try:
            result = self.fn()
        except Exception as e:  # shown to the user by the receiver
            log.info("Task failed", exc_info=e)
            self._emit(self.signals.failed, e)
        else:
            self._emit(self.signals.done, result)
        self._emit(self.signals.finished)

    @staticmethod
    def _emit(signal, *args) -> None:
        try:
            signal.emit(*args)
        except RuntimeError:
            pass  # the app is closing


class Runner(QObject):
    """Starts jobs. Results arrive on the interface thread."""

    def __init__(self, parent: QObject | None = None, threads: int = 4):
        super().__init__(parent)
        self.pool = QThreadPool(self)
        self.pool.setMaxThreadCount(threads)
        self._live: set[_Job] = set()

    def run(self, fn: Callable, done: Callable | None = None, failed: Callable | None = None,
            progress: Callable | None = None, priority: int = 0) -> None:
        """With progress, fn receives a function that it can call with (done, total)."""
        job = _Job(fn)
        here = QObject(self)  # owns the relays of this job
        if progress is not None:
            emit = lambda a, b, s=job.signals: _Job._emit(s.progress, a, b)
            job.fn = lambda: fn(emit)
            job.signals.progress.connect(_Relay(here, progress).call2, Qt.QueuedConnection)
        if done is not None:
            job.signals.done.connect(_Relay(here, done).call1, Qt.QueuedConnection)
        if failed is not None:
            job.signals.failed.connect(_Relay(here, failed).call1, Qt.QueuedConnection)
        self._live.add(job)
        job.signals.finished.connect(_Relay(here, lambda: self._finish(job, here)).call0, Qt.QueuedConnection)
        self.pool.start(job, priority)

    def _finish(self, job: _Job, here: QObject) -> None:
        self._live.discard(job)
        here.deleteLater()


class _Relay(QObject):
    """A receiver that lives on the interface thread, so Qt queues the call to it."""

    def __init__(self, parent: QObject, fn: Callable):
        super().__init__(parent)
        self._fn = fn

    @Slot()
    def call0(self) -> None:
        self._fn()

    @Slot(object)
    def call1(self, value) -> None:
        self._fn(value)

    @Slot(object, object)
    def call2(self, a, b) -> None:
        self._fn(a, b)


class Images(QObject):
    """Loads pictures from GameBanana, with a copy on disk and one in memory."""

    ready = Signal(str)  # key

    def __init__(self, gb, parent: QObject | None = None):
        super().__init__(parent)
        self.gb = gb
        self.runner = Runner(self, threads=6)
        self._waiting: set[str] = set()
        self._bad: set[str] = set()
        QPixmapCache.setCacheLimit(160 * 1024)

    @staticmethod
    def key(source: str, size: QSize, blur: bool) -> str:
        return f"{source}|{size.width()}x{size.height()}|{int(blur)}"

    def get(self, source: str | Path | None, size: QSize, blur: bool = False, cover: bool = True) -> QPixmap | None:
        """Return the picture, or None and load it. "ready" is sent after the load."""
        if not source:
            return None
        source = str(source)
        key = self.key(source, size, blur) + ("" if cover else "|fit")
        pixmap = QPixmap()
        if QPixmapCache.find(key, pixmap):
            return pixmap
        if key not in self._waiting and key not in self._bad:
            self._waiting.add(key)
            self.runner.run(lambda: self._load(source, size, blur, cover),
                            lambda img: self._store(key, img), lambda _e: self._fail(key))
        return None

    def forget(self, source: str | Path) -> None:
        self._bad = {k for k in self._bad if not k.startswith(str(source))}

    def _load(self, source: str, size: QSize, blur: bool, cover: bool) -> QImage:
        if source.startswith(("http://", "https://")):
            path = image_cache() / hashlib.sha1(source.encode(), usedforsecurity=False).hexdigest()
            if not path.is_file():
                data = self.gb.image(source)
                tmp = path.with_suffix(f".{id(size)}")
                tmp.write_bytes(data)
                tmp.replace(path)
        else:
            path = Path(source)
        reader = QImageReader(str(path))
        reader.setDecideFormatFromContent(True)
        reader.setAutoTransform(True)
        img = reader.read()
        if img.isNull():
            raise ValueError(reader.errorString())
        mode = Qt.KeepAspectRatioByExpanding if cover else Qt.KeepAspectRatio
        img = img.scaled(size, mode, Qt.SmoothTransformation)
        if cover:
            img = img.copy((img.width() - size.width()) // 2, (img.height() - size.height()) // 2, size.width(), size.height())
        if blur:
            small = img.scaled(9, 5, Qt.IgnoreAspectRatio, Qt.SmoothTransformation)
            img = small.scaled(img.size(), Qt.IgnoreAspectRatio, Qt.SmoothTransformation)
        return img.convertToFormat(QImage.Format_RGB32 if not img.hasAlphaChannel() else QImage.Format_ARGB32_Premultiplied)

    def _store(self, key: str, img: QImage) -> None:
        self._waiting.discard(key)
        QPixmapCache.insert(key, QPixmap.fromImage(img))
        self.ready.emit(key)

    def _fail(self, key: str) -> None:
        self._waiting.discard(key)
        self._bad.add(key)
        self.ready.emit(key)


def trim_image_cache(limit: int = 250 * 1024 * 1024) -> None:
    files = sorted(((p.stat(), p) for p in image_cache().iterdir() if p.is_file()), key=lambda x: -x[0].st_mtime)
    total = 0
    for st, p in files:
        total += st.st_size
        if total > limit:
            p.unlink(missing_ok=True)
