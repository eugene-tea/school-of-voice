# dmgbuild settings for the School of Voice DMG (scripts/dmg.sh passes the -D defines).
#
# dmgbuild writes the window layout (.DS_Store) itself, so building the DMG never drives
# Finder through AppleScript (which would ask for an Automation approval).
#
# Defines: app=<path to School of Voice.app>, root=<repo root>.
import os

root = defines["root"]  # noqa: F821 (dmgbuild injects `defines`)
app = defines["app"]  # noqa: F821

app_name = os.path.basename(app)

format = "ULFO"  # lzfse: smaller than zlib, read by every macOS the app supports
filesystem = "HFS+"
files = [app]
symlinks = {"Applications": "/Applications"}
icon = os.path.join(root, "packaging", "AppIcon.icns")  # the mounted volume's icon

# A plain window: the app, and the Applications folder to drag it to.
window_rect = ((200, 140), (560, 360))
icon_size = 112
text_size = 13
icon_locations = {app_name: (150, 160), "Applications": (410, 160)}

default_view = "icon-view"
show_status_bar = False
show_tab_view = False
show_toolbar = False
show_pathbar = False
show_sidebar = False
show_icon_preview = False
arrange_by = None
label_pos = "bottom"
