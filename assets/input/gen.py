"""Writes the SteamVR action manifest and default bindings. Run after editing."""
import json, pathlib
here = pathlib.Path(__file__).parent
P, B = "/actions/pointer/in/", "/actions/base/in/"
buttons = ["click", "right_click", "middle_click", "grab"]
controllers = {
    # button: (path without hand, or a (left, right) pair, mode, input name)
    "knuckles": {"click": ("trigger", "button", "click"), "force": "grip",
                 "right_click": ("a", "button", "click"), "middle_click": ("b", "button", "click"),
                 "stick": ("thumbstick", "joystick")},
    "oculus_touch": {"click": ("trigger", "button", "click"), "grab": ("grip", "button", "click"),
                     "right_click": (("x", "a"), "button", "click"), "middle_click": (("y", "b"), "button", "click"),
                     "stick": ("joystick", "joystick")},
    "vive_controller": {"click": ("trigger", "button", "click"), "grab": ("grip", "button", "click"),
                        "right_click": ("application_menu", "button", "click"),
                        "middle_click": ("trackpad", "button", "click"), "stick": ("trackpad", "trackpad")},
}
manifest = {
    "default_bindings": [{"controller_type": c, "binding_url": f"{c}.json"} for c in controllers],
    "actions": [{"name": P + b, "type": "boolean", "requirement": "suggested"} for b in buttons]
    + [{"name": P + "stick", "type": "vector2", "requirement": "suggested"},
       {"name": P + "squeeze", "type": "vector1", "requirement": "optional"},
       {"name": B + "aim", "type": "pose", "requirement": "mandatory"},
       *({"name": f"{B}fingers_{h}", "type": "skeleton", "skeleton": f"/skeleton/hand/{h}", "requirement": "optional"} for h in ("left", "right")),
       {"name": "/actions/base/out/haptic", "type": "vibration", "requirement": "optional"}],
    "action_sets": [{"name": "/actions/base", "usage": "leftright"}, {"name": "/actions/pointer", "usage": "leftright"}],
    "localization": [{"language_tag": "en_US", "/actions/base": "Always on", "/actions/pointer": "While pointing at a screen",
        P + "click": "Left click", P + "right_click": "Right click", P + "middle_click": "Middle click",
        P + "grab": "Grab and move", P + "squeeze": "Grab by squeezing hard", P + "stick": "Scroll, or push and resize while grabbing",
        B + "aim": "Pointer", B + "fingers_left": "Left fingers", B + "fingers_right": "Right fingers", "/actions/base/out/haptic": "Feedback"}],
}
(here / "actions.json").write_text(json.dumps(manifest, indent=2) + "\n")
for name, c in controllers.items():
    pointer, poses, haptics = [], [], []
    for i, hand in enumerate(["left", "right"]):
        root = f"/user/hand/{hand}"
        if "force" in c:
            pointer.append({"path": f"{root}/input/{c['force']}", "mode": "force_sensor", "inputs": {"force": {"output": P + "squeeze"}}})
        for b in (b for b in buttons if b in c):
            path, mode, inp = c[b]
            path = path if isinstance(path, str) else path[i]
            pointer.append({"path": f"{root}/input/{path}", "mode": mode, "inputs": {inp: {"output": P + b}}})
        path, mode = c["stick"]
        pointer.append({"path": f"{root}/input/{path}", "mode": mode, "inputs": {"position": {"output": P + "stick"}}})
        poses.append({"output": B + "aim", "path": f"{root}/pose/tip"})
        haptics.append({"output": "/actions/base/out/haptic", "path": f"{root}/output/haptic"})
    base = {"poses": poses, "haptics": haptics}
    # A wand only guesses at fingers, which is not good enough for gestures.
    if name != "vive_controller":
        base["skeleton"] = [{"output": f"{B}fingers_{h}", "path": f"/user/hand/{h}/input/skeleton/{h}"} for h in ("left", "right")]
    (here / f"{name}.json").write_text(json.dumps({
        "controller_type": name, "name": "VR Overlay defaults", "description": "",
        "bindings": {"/actions/base": base,
                     "/actions/pointer": {"sources": pointer}}}, indent=2) + "\n")
