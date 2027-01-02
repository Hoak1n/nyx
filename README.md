<p align="center"><b>English</b> &nbsp;|&nbsp; <a href="README.ru.md">Русский</a></p>

<p align="center"><img src="docs/banner-en.png" alt="Nyx: your PC, one paw away" width="100%"></p>

<p align="center">
  <a href="https://github.com/Hoak1n/nyx/releases/latest/download/Nyx-Setup.exe"><img src="docs/windows-en.png" alt="Get Nyx for Windows" height="64"></a>
  &nbsp;
  <a href="https://github.com/Hoak1n/nyx/releases/latest/download/Nyx.apk"><img src="docs/android-en.png" alt="Get Nyx for Android" height="64"></a>
</p>

<p align="center">Works over your home Wi-Fi and, if you turn it on, over the internet. No accounts.</p>

<br>

<img src="docs/screen.png" alt="A laptop and a phone showing the same screen" width="48%" align="right">

### Your PC screen, in your hand

See the desktop on your phone, move the mouse with a finger and type from the phone keyboard.

Runs at 30 frames per second. Tap the button to switch to 60.

<br clear="both">
<br>

<img src="docs/files.png" alt="Files moving from a laptop to a phone" width="48%" align="left">

### Files without a cable

Browse folders on the PC, save what you need to the phone, or send files back.

Sending a photo or a link? Press Share in any app on the phone and pick Nyx.

Search by name looks through every drive. Copied text goes both ways too.

<br clear="both">
<br>

<img src="docs/apps.png" alt="A list of running apps and a temperature dial" width="48%" align="right">

### Apps and temperature

Find out what is slowing the PC down and close an app that hangs. Launch a program or a Steam game from the sofa.

CPU and GPU temperature, load, memory and drives, with charts.

If the PC runs hot for over a minute, the phone tells you. With the app closed it checks about every 15 minutes, sometimes less often: Android decides.

<br clear="both">
<br>

<img src="docs/power.png" alt="A clock with a sleeping moon, lock and power buttons" width="48%" align="left">

### Good night, PC

Lock it, put it to sleep or shut it down without getting up.

Shutdown can wait for a timer or until you close the game.

Came back? Unlock the PC with your fingerprint. It is off until you turn it on in the Nyx window: that needs administrator rights once and your Windows password, not a PIN. The password stays on the phone.

**Quiet** keeps the processor from boosting, so the PC runs cooler and makes less noise. **Nap mode** (experimental) locks the PC and turns its screen off, but it stays reachable. Press again and everything goes back to how it was.

<br clear="both">
<br>

### More than one PC

Tap the PC name on the home screen to add another one and switch between them. Each gets its own name, icon and colour. The widget and the Quick Settings button always use the main PC.

### Without opening the app

Put a widget on your phone’s home screen: PC temperature and a lock button. Hold an empty spot, choose Widgets and find Nyx. While you use the phone at home, the widget refreshes the temperature by itself about every five minutes. Need it now? Tap the temperature. There are nine cats to choose from: in the app, open More → Settings → Look. The light theme is there too.

## Install

**On the PC** (Windows 10 or 11)

1. Download `Nyx-Setup.exe` and run it. If Windows shows a blue warning, choose **More info**, then **Run anyway**.
2. Pick a folder and press **Install**. No administrator rights needed.
3. If Windows asks about network access, allow it for **private** networks. Otherwise the phone will not find the PC.

**On the phone** (Android)

1. Download `Nyx.apk`, open it and allow installing from this source. Nyx is not on Google Play.
2. Open Nyx and scan the QR code from the window on your PC. Both devices must be on the same network.

> The app speaks English and Russian. It follows the system language, and you can change it in the settings.

<details>
<summary><b>Why does Windows show a warning?</b></summary>
<br>

Windows does this for programs without a paid publisher certificate, and Nyx has none. The warning does not mean a virus was found, but it does not rule one out either. Download Nyx only from this page.

</details>

## Good to know

- Nyx 1.0 is the first release. It was tested mostly on one Windows 11 laptop and one Android phone, so surprises on other devices are possible.
- There is no iPhone app.
- The phone cannot wake a PC that is asleep or shut down, and it does not enter the Windows password for you. If you want to reach the PC later, use **Nap mode** instead of sleep.
- Found a bug? [Open an issue](https://github.com/Hoak1n/nyx/issues) and tell us your Windows version, your phone model and what you did before it happened. Check screenshots for private things first: issues are public.

## Security

- A phone connects only with the QR code or the code from the PC screen, or with a password if you set one. Without the QR code, Nyx asks you to compare the PC’s fingerprint, so the code never goes to someone else’s device.
- Everything between the phone and the PC is encrypted. Only these two devices have the keys.
- The PC answers only home networks and Tailscale. Internet access is off until you turn it on, and it lets in only phones that are already connected.
- The phone cannot see system folders or the private data of your programs. You can turn off access to drives completely.
- The PC accepts files from the phone only after you press Accept, unless you turn the question off in the settings.
- Lost your phone? Press Disconnect in the Nyx window and its key stops working.

<details>
<summary><b>Using Nyx away from home</b></summary>
<br>

1. In the Nyx window on the PC, open the settings and turn on **Access away from home**.
2. Open Nyx on the phone once at home. After that the phone finds the PC over the internet by itself.

The PC has to be on and awake. The phone and the PC find each other through servers of the [iroh](https://www.iroh.computer) project, which see the IP addresses of both. Data usually goes directly. If the network does not allow that, it passes through an iroh server, which cannot read it. The free iroh servers are meant for testing, and the project does not promise uninterrupted service.

[Tailscale](https://tailscale.com) on both devices works too.

</details>

<details>
<summary><b>Updates</b></summary>
<br>

Once a day Nyx on the PC checks for a new version. It installs quietly when the window is closed and the phone is not connected. Only files signed by the author are accepted. If a new version fails to start, the previous one comes back. You can turn this off in the settings.

The phone app also checks once a day and shows **Update** when a new version is out. It downloads the file and checks the author’s signature, then Android asks you to confirm. The first time, Android also asks you to allow installing from Nyx. Your settings stay.

</details>

<details>
<summary><b>Uninstall</b></summary>
<br>

Open Windows Settings, then Apps, find Nyx and choose Uninstall. Or run `Nyx-Setup.exe` again. Files you received stay where they are.

</details>

<details>
<summary><b>Build from source</b></summary>
<br>

You need [Rust](https://rustup.rs) and Visual Studio Build Tools with the C++ component.

```
cargo build --profile dist
```

The result is `target/dist/nyxd.exe`. Rename it to `Nyx-Setup.exe` and it opens as the installer.

The phone app is in `app`. It needs Node.js, a JDK and the Android SDK:

```
cd app
npm ci
npx expo run:android
```

</details>

## License

Nyx is licensed under [GPL-3.0](LICENSE). Third-party libraries and their licenses: [THIRD-PARTY.txt](THIRD-PARTY.txt).
