# VR Overlay

Your Windows desktop, floating inside any SteamVR game. Early days: one screen
works, with more on the way.

## Use it

1. Unzip the folder anywhere and start SteamVR.
2. Run `VR Overlay.exe`.
3. Point at the screen with a controller.

| | Index | Touch | Vive wand |
|---|---|---|---|
| Left click | trigger | trigger | trigger |
| Right click | A | X / A | menu |
| Middle click | B | Y / B | press trackpad |
| Grab and move | squeeze the grip hard | grip | grip |
| Scroll | thumbstick | thumbstick | trackpad |

While grabbing, push the stick up or down to move the screen away or closer,
and left or right to resize it. The orange bar under the screen also grabs it.
If you lose the screen, open the SteamVR dashboard, choose the VR Overlay tab
and press **Bring it here**.

The sliders button on the bar opens the screen's settings: size, curve, opacity,
frame rate and lock. Two more live in `settings.json`: `grip_force` (how hard to
squeeze, 0 to 1) and `glide` (how softly a carried screen follows, in seconds).
Edit that file while the app is closed.

### Wrist menu

Turn your left wrist towards your face, as if to check a watch. The menu shows
the time, the batteries of your controllers and trackers, and new Discord
messages, and has buttons for your screens and keyboard. Point at it with the
other hand; press a message to read all of it, or the time to switch between 12
and 24 hours. Grab the menu to move it on your arm, and push the stick sideways
while holding it to resize it. The sliders button moves it to the other wrist or
keeps it always visible, and the speaker button stops the buzz for new messages.

Messages come from Windows' own notifications, so Discord's desktop
notifications must be on. The app does not touch Discord or your account, and
never saves messages. If Windows blocks access, the menu says so and takes you
to the right settings page.

Buttons can be changed in SteamVR's controller settings. Settings are kept in
`settings.json` next to the app, and problems are noted in `log.txt`. To remove
the app, quit it and delete the folder.

While it runs, the app turns on SteamVR's `globalActionSetPriority` setting so
that clicking the screen does not also fire in your game. It turns it back off
when it closes, if it was off before.

## Keyboard

Grab it with the grip or by the orange bar. **Free** leaves it where you put it,
**Locked to hand** fixes it to a controller or tracker, and **Follows hand** lets
it drift after the hand but hold still for small movements. The button next to
the hint picks the hand or tracker, and - and + set how far it may lag behind.
Opening it again always brings it back in front of you.

Shift, Ctrl, Alt, Win and Fn apply to the next key; tap twice to keep them on
(Win twice opens the Start menu). Fn turns the numbers into F1 to F12.

**VRChat** types into the VRChat chatbox instead of Windows and shows the text
as you write. Turn on OSC in VRChat's action menu first (Options, OSC).

## Build it

`cargo build --release` on Windows. `cargo run --example preview` draws the
app's panels to `preview/` on any system.

SteamVR bindings in `src/openvr_sys.rs` are generated from `openvr_capi.h` with
`bindgen`. The default controller bindings come from `assets/input/gen.py`.

MIT licensed. OpenVR is © Valve (BSD 3-Clause); the Figtree and Sora fonts are
under the SIL Open Font License.
