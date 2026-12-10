# The installer window people see when they open Studio Record's .dmg:
# the app on the left, an Applications shortcut on the right, drag across.
#
# Read by dmgbuild (https://github.com/dmgbuild/dmgbuild); see
# scripts/make-dmg.sh. `defines` holds the -D values passed on the command line.
#
# No background picture on purpose: Finder draws the window itself, so it
# follows light and dark mode and the icon labels stay readable in both.
import os.path

app = defines["app"]  # noqa: F821 (provided by dmgbuild)
app_name = os.path.basename(os.path.normpath(app))  # also for "….app/"

format = "ULFO"  # LZFSE-compressed, read-only (macOS 10.11+)
files = [app]
symlinks = {"Applications": "/Applications"}
# No hide_extensions: it sets a Finder flag on the app bundle itself, which
# breaks strict code-signature checks once the app is dragged to Applications.
# Finder already hides ".app" by default.

# Volume icon (the disk on the desktop), once the app has one.
icon = defines.get("icon") or None  # noqa: F821

# 560 × 340 pt, icons on one line with room to drag between them.
window_rect = ((200, 200), (560, 340))
default_view = "icon-view"
icon_size = 128
text_size = 14
icon_locations = {
    app_name: (150, 150),
    "Applications": (410, 150),
}
show_status_bar = False
show_tab_view = False
show_toolbar = False
show_pathbar = False
show_sidebar = False
