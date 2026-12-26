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

## Take pictures

Frame the view with your hands: thumbs and index fingers out, other fingers
curled, one hand at each opposite corner. A frame opens between them. Move your
hands apart to make it bigger and together to make it smaller, then pull a
trigger. The picture is what the headset shows inside the frame, with your
screens and other overlays in it. Relax your hands, or press A or B, to cancel.

The gesture needs controllers that sense fingers, such as Index. With any
controller, **Take a picture** in the dashboard tab opens the frame too; close
the dashboard and hold up both hands.

Pictures are saved as PNG in `Pictures\VR Overlay`. In `settings.json`,
`photo_folder` changes that, `photo_gesture` turns the gesture off, and
`photo_left_eye` takes pictures from the left eye instead of the right.

## Good to know

Buttons can be changed in SteamVR's controller settings. Settings are kept in
`settings.json` next to the app, and problems are noted in `log.txt`. To remove
the app, quit it and delete the folder.

While it runs, the app turns on SteamVR's `globalActionSetPriority` setting so
that clicking the screen does not also fire in your game. It turns it back off
when it closes, if it was off before.

## Build it

`cargo build --release` on Windows. `cargo run --example preview` draws the
app's panels to `preview/` on any system.

SteamVR bindings in `src/openvr_sys.rs` are generated from `openvr_capi.h` with
`bindgen`. The default controller bindings come from `assets/input/gen.py`.

MIT licensed. OpenVR is © Valve (BSD 3-Clause); the Figtree and Sora fonts are
under the SIL Open Font License.
