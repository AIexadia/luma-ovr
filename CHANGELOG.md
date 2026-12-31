# Changelog

## 0.29.0

- **Lumas:** a new slider sets how far you can move an open Luma before it is put away, from 5 cm to 1 m. Press **Windows** on the wrist menu and then the sliders to find it. Set high, small moves leave it open and a real throw puts it away.
- **Lumas:** throwing one quickly puts it away even if your hand stops short of that distance.

## 0.28.0

- **Pointer smoothing:** a new slider steadies a shaky hand wherever you point. Press the sliders on the wrist menu to find it under **Menu**. It is off until you move it. Higher is calmer, fast moves stay quick, and a click still lands where you see the dot.
- **Keyboard:** the space bar is bigger, both wider and taller.

## 0.27.0

- **Lumas:** the stars now sit to the left or right of your wrist menu, or on top of it. Choose under **Windows**, then the sliders. The Windows panel opens where the stars are not.
- **Lumas:** they and your other windows now take turns. Opening a Luma hides the windows, and they are back once the last Luma is put away, unless you had hidden them yourself. Showing the windows puts all Lumas away, and hiding them again leaves the Lumas away.
- **Lumas:** bigger ones hang further away and smaller ones closer. After you resize one, it glides to its new distance when you let go.
- **Lumas:** each remembers its size for every program it shows, even if you remove it and make it again later.

## 0.26.0

- **Lumas:** turn any window into a Luma, and it bursts into light that flies to your wrist menu and waits there as a star with its program's icon. Press the star to bring the window to the middle of your view, ready to type in. It follows you with some leeway.
- **Lumas:** grab an open one and move it to send it back to its star. Resizing leaves it open. Several can be open at once and make room for each other. Hold the trigger on a star for its settings.
- **Wrist menu:** **Windows** takes the place of **Add screen** and opens a panel beside the menu, where you make windows, choose what they show, turn them into Lumas or remove them. Its settings have the side it opens on, how much of a show the animation makes (**None**, **Subtle**, **Normal** or **Full**) and how closely Lumas follow you.

## 0.25.0

- **Wrist menu:** on Index and Steam Frame controllers, a new message now plays a short melody through the controller's vibration instead of a plain buzz.
- **Wrist menu:** choose **Melody**, **Buzz** or **Off** for new messages under **Alerts** in the menu's settings. Pressing one plays it right away. Other controllers have **Buzz** and **Off**.
- **Keyboard:** hiding and showing it no longer moves it to you. It stays exactly where you left it, also after a restart, unless **Recenter when shown again** is on. **Recenter** on the wrist menu still brings it along.

## 0.24.0

- **SteamVR dashboard:** Luma OVR no longer draws over it. Everything fades away when you open the dashboard and is back as you left it when you close it.
- **Dashboard tab:** when a button there opens something, such as the keyboard or the list of windows, the tab now tells you to close the dashboard to see it.
- **Wrist tap:** matching is more forgiving, so a tap no longer has to be nearly identical to your recording. If taps are still missed, `log.txt` says why.

## 0.23.0

- **Screens:** a new **Passthrough** switch in each screen's settings lets your game keep getting your controllers' buttons while you point at that screen. The screen still takes your clicks as well.
- **Screens:** **Block Input**, right below it, also makes the screen itself ignore you: no clicks, no scrolling, no grabbing. To end that, point near the screen's bottom right corner and press the button there with both controllers together.

## 0.22.0

- **Screens:** a screen now remembers its size for each desktop and program you show on it. Switch it from Discord to a desktop and back, and each returns to the size it last had there, even after a restart.

## 0.21.0

- **Keyboard:** a **Haptics** slider on the keyboard's **Settings** page sets how strongly its keys vibrate, from off to twice as strong.
- **Keyboard:** keys can now click as you press them. Turn on **Click with each key** on the same page and set the volume next to it.

## 0.20.0

- **Voice typing:** in VRChat, your message no longer goes out while you are still thinking. It waits for 2.5 seconds of silence, or 5 if your sentence isn't finished. If you go on within 4 seconds after that, your words join the same message.
- You can change that time with - and + on the keyboard's **Settings** page.
- Speech that is too long for one VRChat message is now split at the end of a sentence where possible.

## 0.19.0

- **Zoom:** the binocular zoom has been removed. You can still zoom what a screen shows by holding both triggers on it.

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
