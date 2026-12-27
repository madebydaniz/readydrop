"""Check source ownership of shared controls, independently of visual review."""

from pathlib import Path
import re
import sys


src = Path(__file__).resolve().parents[2] / "src"
components = src / "ui/components"
features = {"archive", "flow", "onboarding", "settings", "shelf", "transfer"}

# Check specific control factories, not arbitrary GPUI layout or feature state.
factories = re.compile(
    r"\bfn\s+(?:quick_header|show_in_picker|loading_apps|pill|picker|"
    r"header|back_button|icon_button|info_button|button|radio|switch|percent_slider|"
    r"card|shell|input|loading|validation|choice_label)\s*[(<]"
    r"|\bfn\s+(?:control|row|section|secondary|hint|toggle)\s*[(<].*"
    r"->\s*(?:Stateful<Div>|Div\b|gpui::AnyElement\b)"
    r"|\benum\s+(?:ButtonStyle|ButtonSize|ButtonState|SwitchStyle)\b"
    r"|\bstruct\s+(?:Button|ControlGroup|Editor|TextForm|Pickers)\b"
)
native_picker = re.compile(r"\bchoose_value\b|\bNSPopUpButton\b")
legacy = re.compile(r"\bui::(?:input|form)\b")
internal = re.compile(r"\bbutton::(?:control|styled|header_size)\b|\bheader_size\s*\(")
raw_control = re.compile(
    r"pub(?:\(crate\))?\s+fn\s+(?:button|action|submit|with_state|secondary|dialog|"
    r"icon_button|info_button|percent_slider|header|input|field|select|switch|radio|checkbox|subtitle_action)"
    r"\b[^;{]*?->\s*(?:gpui::)?(?:Stateful\s*<|Div\b)"
)
errors = []
for name in ("button", "form", "input", "picker", "slider"):
    code = (components / f"{name}.rs").read_text(encoding="utf-8")
    if raw_control.search(code):
        errors.append(f"ui/components/{name}.rs exposes a raw control")

for name in ("form", "input", "paragraph"):
    if (src / f"ui/{name}.rs").exists():
        errors.append(f"ui/{name}.rs belongs in ui/components")

for path in sorted(src.rglob("*.rs")):
    rel = path.relative_to(src)
    if components in path.parents or rel.parts[0] == "platform":
        continue
    if Path(rel.parts[0]).stem not in features | {"ui"}:
        continue
    for line_no, line in enumerate(path.read_text(encoding="utf-8").splitlines(), 1):
        if line.lstrip().startswith("//"):
            continue
        if native_picker.search(line) or legacy.search(line) or internal.search(line):
            errors.append(f"{rel}:{line_no} use the shared control API")
        elif factories.search(line):
            # The conflict enum maps a choice to an OS prompt, not a GPUI button.
            if rel.as_posix() == "transfer/conflict.rs" and "-> PromptButton" in line:
                continue
            errors.append(f"{rel}:{line_no} put reusable controls in src/ui/components")

if errors:
    sys.exit("\n".join(errors))
