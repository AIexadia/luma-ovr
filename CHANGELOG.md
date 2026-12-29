# Changelog

## 0.18.0

- **Zoom:** **Center** and **Hand** now show the zoom to both eyes, so there's no need to close one. They use the game's own window on your desktop, so keep it open and not minimized. A larger window is sharper. If a game's window can't be used, the zoom goes below the spot instead.

## 0.17.0

- **Zoom:** the window can now also be in the **Center** of your view, or float above your **Hand** and enlarge what is behind it, like a magnifying glass. Both show the window to one eye and leave the other eye's view plain. Pick them in the zoom's settings.

## 0.16.2

- **Discord:** replies wait longer for Discord on a busy PC and try again before giving up. If one still fails, `log.txt` says at which step, never what you wrote.

## 0.16.1

- **Discord:** the app no longer loses Discord's permission and your known chats when it restarts. If **Connect to Discord** is off after this update, turn it on once more. If a chat you have open in Discord stays silent, open another chat there until the first message shows; the wrist menu now says so too. A message that only Windows knows about now shows as well, after a few seconds.

## 0.16.0

- **Discord:** a reply can carry a picture. Press **Paste** on the keyboard while replying to add the picture from your clipboard, with or without text. You see a small version next to your text before you send it, and **Remove picture** takes it off again. **Paste** also adds copied text.
- **Pictures:** every picture you take in VR now also goes on the clipboard, so you can paste it straight into a reply or any other program. To turn that off, set `photo_copy` to `false` in `settings.json`.

## 0.15.0

- **Zoom:** both eyes now see the same enlarged window. It sits just below the spot it enlarges, which four corners mark. You can put it above instead, or hide the corners.

## 0.14.0

- **Discord:** open a message in the wrist menu and press **Reply** to answer it with the app's keyboard. Enter sends it. Discord comes to the front for a moment while your reply is typed into the right chat, then your game gets the focus back. What was on your clipboard, and any message you had begun to write in Discord, come back too. It needs **Connect to Discord** to be on, under **Alerts** in the wrist menu's settings.

## 0.13.0

- **Discord:** the app can now get messages straight from the Discord app, without Windows notifications, and also from the chat you have open. Turn on **Connect to Discord** under **Alerts** in the wrist menu's settings, then press **Authorize** in Discord. For now only accounts invited as testers can connect. This replaces the attempt from 0.10.0, which did not work.

## 0.12.0

- **Icon:** the app has a new one, a glowing curved screen. In the SteamVR dashboard it comes in your theme's colors.

## 0.11.0

- **Drag bars:** choose whether they sit at the bottom, top, left or right. The new **Bars** page in the wrist menu's settings has the default for all windows, and each window can have its own place in its own settings. The wrist menu's bar has a place of its own too. The switches that hide the bars moved to the same page.
- **Keyboard:** its drag bar now goes away at once when you switch the bars off while the keyboard is open.
- **Discord:** `log.txt` now says when Discord notified, to help find out why a message did not show. It never holds names or what a message says.

## 0.10.0

- **Recenter:** a new button on the wrist menu brings every screen along when you turn around or sit down somewhere else, so what was in front of you is in front again. Turn on **Recenter when shown again** in the wrist menu's settings to have it happen whenever you show everything after hiding it.
- **Drag bars:** the wrist menu now has a bar at the top to drag it to a better spot on your arm. Two switches in its settings hide that bar, or the bars of all other windows. With its bar hidden the trigger no longer drags a window, but the grip always does.
- **Discord:** the wrist menu now also shows messages from the chat you have open in Discord. Discord stays silent about that chat while its window is the active one, so while you wear the headset and have not used Discord for ten seconds, the app makes it inactive. Its window stays where it is. You can switch this off in the wrist menu's settings, under **Alerts**.

## 0.9.0

- **Dragging:** carry files, pictures, selected text and browser tabs from one screen to another. Hold the trigger, point at the other screen and let go. A frame shows where it lands, and letting go between screens puts it back.

## 0.8.1

- **PC load:** the graphics card and its memory could show only a dash on PCs where Windows lists the card more than once. The app now follows the card that is in use, and `log.txt` says why if a number is still missing.

## 0.8.0

- **Updates:** new versions now come by themselves and go in when you close the app. Press **Updates** in the dashboard tab to see what is new, restart into it right away, or switch this off.

## 0.7.0

- **Themes:** give the whole app your own colors. Open the Luma OVR tab in the SteamVR dashboard and press **Theme** to pick one of eight looks, including purple, or mix your own accent and glass with sliders.
- **Pictures:** the picture frame no longer pops up when your hands only happen to look like the gesture, and it goes away about twice as fast when you stop.

## 0.6.4

The first public release.

- **Screens:** put your monitors and single windows anywhere around you, in any SteamVR game, and use them with your controller as a mouse. Move, resize, curve, fade and lock them, attach them to a hand or tracker, and save three layouts.
- **Both hands:** grip a screen with both hands to stretch it, or hold both triggers on it to zoom what it shows.
- **Keyboard:** place it anywhere or attach it to a controller or tracker. It can type straight into the VRChat chatbox, and has layouts to choose from or make yourself.
- **Voice typing:** speak English and it is typed. Everything runs on your PC, after one download.
- **Wrist menu:** time, controller and tracker batteries, PC load, Discord and other notifications, music controls and your own shortcut buttons.
- **Pictures:** frame a part of your view with both hands to take a picture of it.
- **Binocular zoom:** tap your controllers together at your eyes to look closer.
- **Easy on your games:** screens you are not looking at use less of your PC.
