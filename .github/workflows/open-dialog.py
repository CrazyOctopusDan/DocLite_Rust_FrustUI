"""Select synthetic files in the Windows test process's native Open dialog."""
import ctypes as c
from ctypes import wintypes as w
from pathlib import Path
import sys
import time

user32 = c.WinDLL("user32", use_last_error=True)
callback = c.WINFUNCTYPE(w.BOOL, w.HWND, w.LPARAM)


def bind(name, result, *args):
    fn = getattr(user32, name)
    fn.argtypes, fn.restype = args, result
    return fn


windows = bind("EnumWindows", w.BOOL, callback, w.LPARAM)
children = bind("EnumChildWindows", w.BOOL, w.HWND, callback, w.LPARAM)
get_pid = bind("GetWindowThreadProcessId", w.DWORD, w.HWND, c.POINTER(w.DWORD))
get_class = bind("GetClassNameW", c.c_int, w.HWND, w.LPWSTR, c.c_int)
get_parent = bind("GetParent", w.HWND, w.HWND)
get_id = bind("GetDlgCtrlID", c.c_int, w.HWND)
visible = bind("IsWindowVisible", w.BOOL, w.HWND)
enabled = bind("IsWindowEnabled", w.BOOL, w.HWND)
is_child = bind("IsChild", w.BOOL, w.HWND, w.HWND)
send = bind("SendMessageTimeoutW", c.c_ssize_t, w.HWND, w.UINT, w.WPARAM,
            w.LPARAM, w.UINT, w.UINT, c.POINTER(c.c_size_t))
post = bind("PostMessageW", w.BOOL, w.HWND, w.UINT, w.WPARAM, w.LPARAM)

pid = int(sys.argv[1])
paths = [Path(p) for p in sys.argv[2:]]
if pid <= 0 or not paths or not all(p.is_absolute() and p.is_file() for p in paths):
    sys.exit("Expected the test PID and existing absolute file paths")
if len({p.parent for p in paths}) > 1:
    sys.exit("Multi-select requires files in one directory")
selection = str(paths[0]) if len(paths) == 1 else " ".join(f'"{p}"' for p in paths)


def owned(hwnd):
    owner = w.DWORD()
    return hwnd and get_pid(hwnd, c.byref(owner)) and owner.value == pid


def class_name(hwnd):
    buf = c.create_unicode_buffer(256)
    get_class(hwnd, buf, len(buf))
    return buf.value


def controls(parent=None):
    result = []

    @callback
    def collect(hwnd, unused):
        if owned(hwnd) and visible(hwnd):
            result.append(hwnd)
        return True

    if parent:
        children(parent, collect, 0)
    else:
        windows(collect, 0)
    return result


def locate():
    for dialog in controls():
        if class_name(dialog) != "#32770" or not enabled(dialog):
            continue
        widgets = controls(dialog)
        buttons = [h for h in widgets if class_name(h) == "Button" and get_id(h) == 1]
        edits = [h for h in widgets if class_name(h) == "Edit" and enabled(h)
                 and class_name(get_parent(h)) == "ComboBox"]
        # The file name combo is cmb13 (1148). Avoid the address and search fields.
        preferred = [h for h in edits if get_id(get_parent(h)) == 1148]
        edits = preferred or edits
        if len(edits) == 1 and len(buttons) == 1:
            return dialog, edits[0], buttons[0]


def edit_message(msg, size, buf):
    result = c.c_size_t()
    if not owned(dialog) or not owned(edit) or not is_child(dialog, edit):
        sys.exit("Open dialog changed while selecting files")
    if not send(edit, msg, size, c.addressof(buf), 2, 2000, c.byref(result)):
        raise c.WinError(c.get_last_error())
    return result.value


deadline = time.monotonic() + 20
while time.monotonic() < deadline:
    match = locate()
    if match:
        time.sleep(0.25)
        if locate() == match:
            break
    time.sleep(0.1)
else:
    sys.exit(f"No unique native Open dialog for test PID {pid}")

dialog, edit, button = match
print(f"Found native file dialog in PID {pid}", flush=True)
text = c.create_unicode_buffer(selection)
actual = c.create_unicode_buffer(len(text) + 1)
if not edit_message(0x000C, 0, text):  # WM_SETTEXT
    sys.exit("File name edit rejected the selection")
time.sleep(0.15)
edit_message(0x000D, len(actual), actual)  # WM_GETTEXT
if actual.value != selection:
    sys.exit("File name readback mismatch")
print(f"Filled and checked {len(paths)} path(s)", flush=True)
if not owned(dialog) or not owned(button) or not is_child(dialog, button) or not enabled(button):
    sys.exit("Open button unavailable")
# Deliver the Open button's BN_CLICKED notification only to its own dialog.
if not post(dialog, 0x0111, 1, button):  # WM_COMMAND, IDOK
    raise c.WinError(c.get_last_error())
print("Invoked Open", flush=True)
deadline = time.monotonic() + 8
while owned(dialog) and visible(dialog):
    if time.monotonic() >= deadline:
        sys.exit("Open dialog did not close")
    time.sleep(0.05)
