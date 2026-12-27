"""Start the interface. Only one copy runs at a time."""

from __future__ import annotations

import logging
import os
import signal
import sys

from PySide6.QtCore import QTimer
from PySide6.QtNetwork import QLocalServer, QLocalSocket
from PySide6.QtWidgets import QApplication

from .. import APP_ID, APP_NAME, VERSION
from ..config import cache_dir
from ..gamebanana import parse_link
from ..service import Service
from ..sysenv import use_portal_dialogs
from . import theme
from .window import Window

_SOCKET = f"{APP_ID}-{os.getuid()}"


def _hand_over(text: str) -> bool:
    """Give the link to the copy that already runs."""
    s = QLocalSocket()
    s.connectToServer(_SOCKET)
    if not s.waitForConnected(400):
        return False
    # On Wayland, only this token lets the first copy bring its window to the front.
    token = os.environ.get("XDG_ACTIVATION_TOKEN", "")
    s.write(f"{token}\t{text}\n".encode())
    s.waitForBytesWritten(1000)
    s.waitForReadyRead(1500)
    s.disconnectFromServer()
    return True


def run(link: str = "") -> int:
    cache_dir().mkdir(parents=True, exist_ok=True)
    logging.basicConfig(filename=cache_dir() / "log.txt", filemode="w", level=logging.INFO,
                        format="%(asctime)s %(levelname)s %(message)s")
    logging.getLogger("urllib3").setLevel(logging.WARNING)
    if getattr(sys, "frozen", False):
        use_portal_dialogs()
    app = QApplication(sys.argv[:1])
    app.setApplicationName(APP_ID)
    app.setApplicationDisplayName(APP_NAME)
    app.setApplicationVersion(VERSION)
    app.setDesktopFileName(APP_ID)
    if _hand_over(link):
        return 0
    sys.excepthook = lambda *e: logging.error("Unexpected error", exc_info=e)
    signal.signal(signal.SIGINT, lambda *_: app.quit())
    signal.signal(signal.SIGTERM, lambda *_: app.quit())
    beat = QTimer()  # lets Python handle the signals above
    beat.start(500)
    beat.timeout.connect(lambda: None)

    theme.apply(app)
    window = Window(Service())
    server = QLocalServer()
    server.setSocketOptions(QLocalServer.UserAccessOption)
    QLocalServer.removeServer(_SOCKET)
    server.listen(_SOCKET)

    def receive() -> None:
        s = server.nextPendingConnection()
        if s is None:
            return

        def read() -> None:
            text = bytes(s.readAll().data()).decode("utf-8", "replace").rstrip("\n")
            s.write(b"ok\n")
            s.flush()
            token, _, text = text.partition("\t")
            if token:
                os.environ["XDG_ACTIVATION_TOKEN"] = token  # Qt reads it in activateWindow
            window.setWindowState(window.windowState() & ~window.windowState().WindowMinimized)
            window.raise_()
            window.activateWindow()
            if found := parse_link(text):
                window.open_link(found)

        s.readyRead.connect(read)
        if s.bytesAvailable():
            read()

    server.newConnection.connect(receive)
    window.show()
    if found := parse_link(link):
        QTimer.singleShot(300, lambda: window.open_link(found))
    code = app.exec()
    server.close()
    return code
