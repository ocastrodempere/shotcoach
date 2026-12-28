// Fullscreen + landscape lock for camera setup/recording.
// Browsers gate both behind a user gesture; iOS Safari cannot do element
// fullscreen or orientation lock on iPhone, so failures fall back to the
// on-screen portrait warning in CameraSetup.
export async function enterCameraDisplayMode(): Promise<void> {
  try {
    if (!document.fullscreenElement) {
      try {
        await document.documentElement.requestFullscreen({ navigationUI: 'hide' });
      } catch {
        // Some browsers reject the options dictionary; retry plainly.
        await document.documentElement.requestFullscreen();
      }
    }
  } catch {
    // Fullscreen unavailable (e.g. iPhone Safari): continue in a normal tab.
  }

  try {
    await screen.orientation.lock('landscape');
  } catch {
    // Orientation lock needs fullscreen and is Android-Chrome-only in practice.
  }
}

export function exitCameraDisplayMode(): void {
  try {
    screen.orientation.unlock();
  } catch {
    // Not locked.
  }

  if (document.fullscreenElement) {
    void document.exitFullscreen().catch(() => undefined);
  }
}
