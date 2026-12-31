# Luma OVR

Your Windows desktop, single windows, a keyboard and a wrist menu, floating
inside any SteamVR game. Free, open source, nothing to install.

## Use it

1. Download the zip from [Releases](https://github.com/AIexadia/luma-ovr/releases),
   unzip all of it anywhere and start SteamVR.
2. Run `Luma OVR.exe`.
3. Point at the screen with a controller.

| | Index | Touch | Vive wand |
|---|---|---|---|
| Left click | trigger | trigger | trigger |
| Right click | A | X / A | menu |
| Middle click | B | Y / B | press trackpad |
| Grab and move | squeeze the grip hard | grip | grip |
| Scroll | thumbstick | thumbstick | trackpad |

While grabbing, push the stick up or down to move the screen away or closer,
and left or right to resize it. The bar in your accent color
under the screen also grabs it with the trigger.
Grab it with both hands and move them apart or together to stretch or shrink it;
this works for the keyboard and the wrist menu too.

Drag files, pictures, selected text or browser tabs from one screen to another as
on a desk: hold the trigger, point at the other screen and let go. A frame shows
where it will land. Let go between screens to put it back. Windows does not allow
drops into programs that run as administrator.

To zoom what is on a screen, point at it with both hands, hold both triggers and
move them apart or together, like two fingers on a phone. That works in programs
that understand touch, such as browsers, photos and maps.

If you lose the screen, open the SteamVR dashboard, choose the Luma OVR tab
and press **Bring all here**.

Everything fades away while the SteamVR dashboard is open, so that nothing covers it,
and is back as you left it once you close it.

### Drag bars

Screens, the keyboard, the wrist menu and the menu for the wrist tap have a bar
in your accent color to drag them by with the trigger. The one on the wrist menu
moves the menu on your arm, where it then stays. **Put it back** in its settings
undoes that.

To change the bars, press the sliders on the wrist menu and then **Bars**. The first
half is about the bar on that menu, the second about those of all other windows:
switch them off, or put them at the bottom, the top, the left or the right. The
place for other windows is a default. Each screen, the keyboard and both of the
other menus have **Drag bar** in their own settings to sit elsewhere.

Without the bars the trigger no longer moves windows by accident, but the grip
always does. **Hide toolbar** below is something else: it hides all the buttons
under one screen, and its bar with them, until you point at their place.

### Screens

Point at a screen to bring out its toolbar. From left to right: the drag bar (unless
it sits elsewhere), choose what it shows, make it smaller or bigger, open its
settings, lock it in place, close it. When you change what it shows, it goes back to
the size it last had for that desktop or program. The settings hold size, curve,
opacity, frame rate and:

- **Where it stays**: in the room, attached to a hand or tracker, or following
  one while ignoring small movements. Press the name to pick another hand or
  tracker.
- **Snapping**: off unless you turn it on. Lines the screen up with its
  neighbours while you place it.
- **Save power**: on unless you turn it off. A screen beside where you look gets
  at most 15 pictures a second, and one out of view gets 2, which leaves more of
  the PC to your game. It is back at full speed when you look at it or point at it.
- **Auto-hide**: off unless you turn it on. The screen fades away a second after
  you look elsewhere and returns when you look back at its place.
- **Hide toolbar**: off unless you turn it on. Keeps the toolbar under this
  screen out of sight. Point just below the screen for a moment to see it.
- **Passthrough**: off unless you turn it on. Your game keeps getting the
  controllers' buttons while you point at the screen, and the screen gets them too.
- **Block Input**: off unless you turn it on. Goes one step further than
  Passthrough: the screen itself now ignores your pointers as well, so nothing
  clicks, scrolls or moves it. To end that, point near its bottom right corner and
  press the button there with both controllers together. Passthrough stays on.

**Add screen** in the dashboard tab, or **Windows** and then **New window** on the
wrist menu, lists your monitors and open windows. If a window closes, its screen waits and returns with it. Menus
that a program opens as separate windows only show on a monitor screen. On
Windows 10, Windows draws a yellow edge around a captured window.

**Recenter** on the wrist menu brings everything along when you turn around or sit
down somewhere else: what was in front of you is in front of you again, and what
was to your left is to your left. Height counts too, and locked screens come
along. Whatever is attached to a hand or tracker stays with it. To have this
happen by itself whenever you show everything again after hiding it, press the
sliders on the wrist menu and turn on **Recenter when shown again**.

The app remembers the spot you placed your screens for. Moving one while you stand
there, even turned to the side, does not change what counts as the front. Moving
one to somewhere else in the room makes it belong to the new spot.

**Save layout** and then 1, 2 or 3 remembers every screen as it is now; pressing
the number later brings that back. **Start with SteamVR** is there too. Turn it
off before deleting the app.

If the pointer trembles with your hand, press the sliders on the wrist menu and drag
**Pointer smoothing** up. It takes out the shaking and still keeps up with fast
moves, on screens, menus and the keyboard alike. **Off** follows the hand exactly.

Two more settings live in `settings.json`: `grip_force` (how hard to squeeze, 0
to 1) and `glide` (how softly a carried screen follows, in seconds). Edit that
file while the app is closed.

### Lumas

A Luma is a window that waits as a small star beside your wrist menu, with its
program's icon on it, until you need it.

- **Press the star** and the window flies out to the middle of your view and gets
  the keyboard. It comes along when you turn or walk away, but leaves small looks
  around alone, and stays still while you use it.
- **Grab the window and move it** in any way, by its bar or anywhere with the grip,
  or throw it, and it bursts into light that flies back to its star. Pressing the star again does
  the same, and also works for one that is locked. Resizing it with both hands or
  the stick does not send it away.
- **Open several** and they make room for each other. Bigger ones hang further away
  and smaller ones closer. Each keeps its size for every program it shows.
- **Hold the trigger on the star** for its settings, as a Luma has no toolbar. Its
  bar is only there if bars are switched on.

**Windows** on the wrist menu opens a panel beside it. There you make new windows,
choose what each one shows, turn them into Lumas and back with the star, or remove
them. The sliders at its top set where the stars sit (left of the menu, on top or to
the right; the panel keeps clear of them), how much
of a show the stars make, from nothing at all to **Full**, and how closely open Lumas
follow your view. The slider below sets how far you can move a Luma before it goes
back: far to the right it takes a real throw, and anything less leaves it open.

Lumas and your other windows take turns. Opening a Luma hides the windows until the
last one is back at its star, unless they were hidden already. Showing the windows
sends all Lumas home. After a restart they all wait as stars. A gray star means that its program is not open on your PC.

### Wrist tap

Tap twice behind your wrist with the other controller to hide your screens and
keyboard, and again to bring them back. The wrist menu stays. It only knows your
own tap: press **Wrist tap** in the dashboard tab, close the dashboard, press
**Record your tap** and do it five times, with a short pause after each. From
then on a tap has to land in the same place, turned the same way, at about the
same speed and rhythm, and stop as suddenly. Controllers cannot feel how hard
you tap, so speed stands in for that.

While that menu is open nothing hides, and it says what was different when a try
does not match. **Loose**, **Close** and **Exact** set how strict it is. If taps
still go unnoticed, `log.txt` next to the app says what was off about each.

### Theme

Press the **Theme** button in the dashboard tab to change the colors of every
menu, the keyboard and the pointers. Pick a ready-made theme, or move the sliders
to mix your own accent and glass. What you mix is kept as **Yours**, also while
you try another one. Words stay readable with any color.

### Updates

New versions come by themselves. The app looks for one shortly after it starts
and every six hours, downloads it in the background and puts it in place when you
close the app, so nothing interrupts your game. **Updates** in the dashboard tab
shows what is new, has a button to restart into the new version right away, and a
switch to turn all of this off. With it off, the app only looks when you press the
button. Settings, layouts and the speech model stay as they are.

Updates come from this page's releases, and only the files that belong to the app
are replaced. A download that is not exactly the released file is thrown away. If
an update cannot be put in place, or is interrupted, the version you have keeps
working and the next start tries again.

### Wrist menu

Turn your left wrist towards your face, as if to check a watch. The menu shows
the time, how busy the PC is, the batteries of your controllers and trackers,
and new Discord messages, and has buttons for your screens and keyboard. Point
at it with the other hand; press a message to read all of it, or the time to
switch between 12 and 24 hours. Grab the menu to move it on your arm, and push
the stick sideways while holding it to resize it. The speaker button keeps the
controller quiet when new messages come.

The sliders button has three pages:

- **Menu**: which wrist, always or only when looked at, and whether to show the
  PC's load. That is measured every two seconds, only while the menu shows.
- **Alerts**: what the controller does for a new message, a melody, a buzz or
  nothing, and which apps besides Discord may notify you here. Only Index and
  Steam Frame controllers can play the melody; others always buzz. An app appears in
  the list once it has sent a Windows notification. *Connect to Discord* is
  explained below.
- **Shortcuts**: up to six buttons that press keys, such as muting yourself in
  Discord. They hang under the menu. Discord and other programs react if you set
  the same keys there as a keybind; the menu shows how. A program running as
  administrator does not receive them.

While music or a video plays, a strip under the menu shows it, with buttons to
pause and skip. It works with every program that Windows' own media keys
control, such as Spotify and browsers. The speech bubble shows the song in
VRChat's chatbox while it plays; anything you type there goes first. VRChat
needs OSC switched on for that.

Messages come from Windows' own notifications, so Discord's desktop
notifications must be on, unless you connect to Discord as below. Of apps you
have not chosen, it only reads the name, and keeps that for the list. If Windows
blocks access, the menu says so and takes you to the right settings page. The
app never saves messages.

*Connect to Discord*, under Alerts, gets them from the Discord app on your PC
instead. Press it, then press **Authorize** in Discord, once. This works without
Windows' notifications, and also for the chat that is open in Discord, which
Discord never notifies about. The app learns which chats you have as they
notify: if a private chat stays quiet, open another one in Discord until its
next message has come. A server's channel that you mute later is quiet again
after the app restarts, a private chat once you connect anew.

Once connected, open a message and press **Reply** to answer it with the app's
keyboard. Nothing is sent until you press Enter. Discord then comes to the front
for a moment while the app types your reply into that chat, and your game gets
the focus back. What was on your clipboard, and any message you had begun to
write in Discord, come back too. **Paste** on the keyboard adds the picture or
text on your clipboard to the reply, and **Remove picture** takes a picture off
again.

Apart from replies you send this way, the app only listens. The
permission and the numbers of your private chats are in `discord.key`, which only
your Windows account can read. Switching it off gives the permission back.
Discord has not approved the app for everybody yet, so it lets in only accounts
that were invited as testers.

### Take pictures

Frame the view with your hands: thumbs and index fingers out, other fingers
curled, one hand at each opposite corner. A frame opens between them. Move your
hands apart to make it bigger and together to make it smaller, and turn your
palms to turn the frame. Then pull a trigger. The picture is what the headset
shows inside the frame, with your screens and other overlays in it. Relax or
lower your hands, or press A or B, to cancel.

The gesture needs controllers that sense fingers, such as Index. With any
controller, **Take picture** in the dashboard tab opens the frame too; close
the dashboard and hold up both hands.

Pictures are saved as PNG in `Pictures\Luma OVR`, and the latest one is also on
the clipboard, so Ctrl+V pastes it into Discord and other programs. In
`settings.json`, `photo_folder` changes the folder, `photo_copy` turns the
copying off, `photo_gesture` turns the gesture off, and
`photo_left_eye` takes pictures from the left eye instead of the right.

## Good to know

Buttons can be changed in SteamVR's controller settings. Settings are kept in
`settings.json` next to the app, and problems are noted in `log.txt`. To remove
the app, quit it and delete the folder.

While it runs, the app turns on SteamVR's `globalActionSetPriority` setting so
that clicking the screen does not also fire in your game. It turns it back off
when it closes, if it was off before.

## Keyboard

Grab it with the grip or by its drag bar. **Free** leaves it where you put it,
**Locked to hand** fixes it to a controller or tracker, and **Follows hand** lets
it stay put while you type or gesture, then move and turn to the hand once the hand
stays somewhere else. The button next to the hint picks the hand or tracker, and
- and + set how far the hand may go before the keyboard comes along.
Hiding and showing it leaves it where it was, unless **Recenter when shown again**
is on: then it comes to you if it is out of reach or behind you. To fetch it, press
**Recenter** on the wrist menu, or **Bring all here** on the dashboard tab while the
keyboard is open.

Shift, Ctrl, Alt, Win and Fn apply to the next key; tap twice to keep them on
(Win twice opens the Start menu). Fn turns the numbers into F1 to F12.

**Paste to game**, on the keyboard and the wrist menu, brings the running VR
game to the front and presses Ctrl+V in it, for example to paste a video link
copied on the desktop. Select the game's text box first.

**VRChat** types into the VRChat chatbox instead of Windows and shows the text
as you write. Turn on OSC in VRChat's action menu first (Options, OSC).

The **microphone** types what you say, in English. With VRChat on, the words
show above your head while you speak and are sent when you pause, normally for
2.5 seconds, or twice that if the sentence is not over. Go on within 4 seconds
after that and it joins the same message. Without VRChat, the words are typed
wherever the PC's cursor is. It uses the microphone chosen in Windows.
Everything happens on your PC: nothing you say is recorded or sent anywhere,
except the text that you see. The first time, it asks to download a speech model
(140 MB, 170 MB on the disk, in the `voice` folder beside the app). While it is
off it costs nothing. While you speak it uses up to about a sixth of one
processor core, and about 250 MB of memory until a minute after you stop.

**Settings**, at the bottom right, holds the rest: whether speech is sent after
a pause and how long that pause is, a button to delete the speech model, how
strongly the controllers vibrate, whether keys click and how loud, and which keys
there are. The clicks play on the device Windows plays sound on, which SteamVR
sets to the headset. Choose US, UK, Dvorak, Colemak, German, French or Spanish, or press **Change the keys**
to make your own: pick a key, then change what it types, swap it with another,
make it wider or narrower, split it in two or remove it. AltGr gives the third
character of a key, as on real keyboards of those layouts.

## Build it

`cargo build --release` on Windows. `cargo run --example preview` draws the
app's panels to `preview/` on any system. If you make your own version of the
app, put your repository in `RELEASES` in `src/update.rs`, or it updates to this
one.

SteamVR bindings in `src/openvr_sys.rs` are generated from `openvr_capi.h` with
`bindgen`. The default controller bindings come from `assets/input/gen.py`.

MIT licensed. OpenVR is © Valve (BSD 3-Clause); the Figtree and Sora fonts are
under the SIL Open Font License. Voice typing downloads
[sherpa-onnx](https://github.com/k2-fsa/sherpa-onnx) (Apache 2.0), ONNX Runtime
and the Silero speech detector (MIT), and
[Parakeet TDT-CTC 110M](https://huggingface.co/nvidia/parakeet-tdt_ctc-110m) by
NVIDIA (CC BY 4.0), in a version made smaller by the authors of sherpa-onnx.
