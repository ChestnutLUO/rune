# Privacy Policy

**Last Updated: January 2, 2027**

**Introduction**

This Privacy Policy outlines how Rune (Rune Player) ("we," "our," or "the application") manages information. We prioritize your privacy and are committed to transparency.

**Information Collection**

You can play a local music library without registering a Rune account. Rune does not collect usage statistics, track your behavior for analytics, or use cookies or similar technologies.

**Local Data Storage**

Rune stores your music library information, playback preferences, custom playlists and analysis results on your device. Rune uses the library ID to identify the source of a track locally. It never sends this ID to a scrobbling service.

When you connect a scrobbling service, Rune saves an account record on your device with the service ID, your username and a credential reference. At startup, Rune uses that reference to retrieve the credential from its local store and sign in again. When you log out, Rune removes the account record and its credential reference from settings and asks the local store to delete the credential.

**Sound and Playback of Other Apps (macOS)**

"Visualize system playback" is off until you turn it on. It lets visuals follow the music that Rune plays. If you choose "All apps", visuals also follow another app that is playing while Rune plays nothing. Then:

- Rune listens to the sound of that one app. This is everything you hear from it, including calls and notification sounds. Rune never listens to all apps at once, and it stops when the app pauses, when Rune plays, or when you turn the setting off.
- Rune reads which apps are playing and the title, artist, album, cover, length and position of what they play, and shows this for the app that visuals follow.

Rune holds the sound and these details only in memory. It does not save them or send them anywhere, not even to your other devices that are connected to Rune. macOS asks for your permission before Rune can listen.

**Third-Party Services**

Rune does not include third-party advertising or analytics. Scrobbling is optional. In **Settings → Playback**, you can connect a service to share what you are listening to. You can log out of each service there. This stops reports of new listens. Reports already in progress may still be sent or retried.

Each connected service receives the artist and track title in both now-playing updates and recorded listens (scrobbles). Both kinds of report include the album name when available. A recorded listen also includes a timestamp. Rune currently omits the album artist from playback reports, including reports to Last.fm and Libre.fm, which support this optional field.

- **Last.fm** receives your username and password at login and returns a session key. Rune sends that key with each playback report. Rune includes your Last.fm API key in each request and uses your API secret locally to sign it. Only now-playing updates include the track duration when available.
- **Libre.fm** receives your username and password at login, along with an authentication token derived from both. It returns a session key that Rune sends with each playback report. Rune includes a fixed API key in each request. Only now-playing updates include the track duration when available.
- **ListenBrainz** receives your user token in the authorization header when Rune validates the token and when it submits playback reports. Both kinds of report identify the media player as `rune` and include the track duration when available.

**Data Security**

Your device's security settings help protect locally stored information. Rune sends scrobbling credentials and playback reports to the selected service's HTTPS endpoint. The service handles the information it receives under its own privacy policy.

**Children's Privacy**

If a child connects a scrobbling account, the selected service receives the information described above.

**Changes to This Privacy Policy**

We may update this Privacy Policy as the application evolves. Users will be notified of any significant changes through the application or our GitHub repository.

**Your Rights Under GDPR and CCPA**

To access, correct, delete or export listening data sent to a scrobbling service, or to restrict or object to its use, contact that service. For questions or requests about data handled by Rune, use the contact below.

**Contact Information**

For privacy-related questions or concerns, please contact us through our [GitHub repository](https://github.com/losses/rune).
