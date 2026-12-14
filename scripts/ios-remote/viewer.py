#!/usr/bin/env python3
"""Show the tunneled iOS display and controls in a Qt window."""
import os
import sys

from PySide6.QtCore import Qt, QUrl
from PySide6.QtGui import QIcon, QKeySequence, QShortcut
from PySide6.QtWebEngineCore import QWebEngineScript
from PySide6.QtWebEngineWidgets import QWebEngineView
from PySide6.QtWidgets import QApplication

# Keep serve-sim's video and input handling. Adapt only the pinned viewer's
# layout so its display and controls fit in a single desktop window.
simulator_layout = """
const css = document.createElement('style');
css.textContent = `
  html, body { margin: 0; background: #111; overflow: hidden; }
  div.h-screen.bg-page:has([data-device-chrome]) {
    background: #111; padding: 0 !important; gap: 0;
  }
  div:has(> [data-device-chrome]) {
    width: auto !important; height: 100vh;
    flex-direction: row !important; gap: 0 !important;
  }
  [data-device-chrome] {
    width: min(calc(100vw - 46px), calc(100vh * var(--screen-ratio, 0.46))) !important;
    max-width: none !important; flex-shrink: 0;
  }
  [data-device-chrome] img, [data-device-chrome] canvas {
    border-radius: 0 !important; box-shadow: none !important;
  }
  div:has(> [aria-label="Simulator actions"]) {
    width: 46px; height: 100vh; flex: 0 0 46px;
    justify-content: flex-start; align-items: flex-start;
    background: var(--serve-sim-panel-bg, #ebebee);
  }
  [aria-label="Simulator actions"] {
    border: 0 !important; border-radius: 0 !important; padding: 6px !important;
    align-self: flex-start !important; gap: 0 !important; box-shadow: none !important;
  }
  [aria-label="Simulator actions"] > div {
    flex-direction: column; gap: 8px;
  }
  [aria-label="Simulator status"], [aria-label="Accessibility overlay"],
  button[aria-label="Show device frame"], button[aria-label="Hide device frame"],
  [role="separator"][aria-label^="Resize simulator width"],
  div:has(> button[aria-label="Open tools panel"]),
  div:has(> button[title="Devices"]) { display: none !important; }
`;
document.head.append(css);

let frameHidden = false;
function updateDisplay() {
  const frameToggle = document.querySelector('button[aria-label="Hide device frame"]');
  if (frameToggle && !frameHidden) {
    frameHidden = true;
    frameToggle.click();
  }
  const screen = document.querySelector('[data-device-chrome]');
  const ratio = screen?.style.aspectRatio;
  if (ratio && screen.style.getPropertyValue('--screen-ratio') !== ratio) {
    screen.style.setProperty('--screen-ratio', ratio);
  }
}
new MutationObserver(updateDisplay).observe(document.body, {
  childList: true, subtree: true, attributes: true,
  attributeFilter: ['aria-label', 'style'],
});
updateDisplay();
"""

preview_url = sys.argv[1].rstrip("/") + "/"

def save_media(download):
    url = download.url().toString()
    if (
        url.startswith((preview_url, "blob:" + preview_url, "data:image/png;"))
        and download.suggestedFileName().lower().endswith((".png", ".mp4"))
    ):
        download.accept()

# Qt WebEngine's Vulkan fallback can hang or crash on close under Wayland.
# The preview only needs a video stream and standard controls.
if sys.platform.startswith("linux"):
    chromium_flags = os.environ.get("QTWEBENGINE_CHROMIUM_FLAGS", "")
    os.environ["QTWEBENGINE_CHROMIUM_FLAGS"] = f"{chromium_flags} --disable-gpu".strip()

app = QApplication([])
app.setDesktopFileName("futo-ios-simulator")
app.setApplicationDisplayName("iPhone Simulator")
app.setWindowIcon(QIcon.fromTheme("phone-apple-iphone"))

window = QWebEngineView()
window.setWindowTitle("iPhone Simulator")
window.setAttribute(Qt.WidgetAttribute.WA_DeleteOnClose)
window.setMinimumSize(300, 440)
window.resize(437, 850)
layout_script = QWebEngineScript()
layout_script.setInjectionPoint(QWebEngineScript.InjectionPoint.DocumentReady)
layout_script.setSourceCode(simulator_layout)
window.page().scripts().insert(layout_script)
reload_page = QShortcut(QKeySequence.StandardKey.Refresh, window)
reload_page.activated.connect(window.reload)
window.page().profile().downloadRequested.connect(save_media)
window.load(QUrl(preview_url))
window.show()
raise SystemExit(app.exec())
