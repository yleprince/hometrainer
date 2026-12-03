// Screen Wake Lock: Android dims and sleeps the screen mid-ride, which drops the BLE
// link. The browser releases the lock whenever the tab is hidden, so it is taken again
// when the tab becomes visible, for as long as it is wanted.
//
// Emits `change` (CustomEvent, detail `{ held, error }`).

export class ScreenWakeLock extends EventTarget {
  constructor() {
    super();
    this.sentinel = null;
    this.wanted = false;
    document.addEventListener("visibilitychange", () => {
      if (this.wanted && !this.sentinel && document.visibilityState === "visible") {
        this.acquire();
      }
    });
  }

  static isSupported() {
    return "wakeLock" in navigator;
  }

  get held() {
    return this.sentinel !== null;
  }

  emit(error = null) {
    this.dispatchEvent(new CustomEvent("change", { detail: { held: this.held, error } }));
  }

  /** Keeps the screen on until release(); re-taken after the tab is shown again. */
  async acquire() {
    this.wanted = true;
    if (this.sentinel) return;
    if (!ScreenWakeLock.isSupported()) {
      this.emit(new Error("Wake Lock API unsupported"));
      return;
    }
    try {
      const sentinel = await navigator.wakeLock.request("screen");
      this.sentinel = sentinel;
      sentinel.addEventListener("release", () => {
        if (this.sentinel === sentinel) this.sentinel = null;
        this.emit();
      });
      this.emit();
    } catch (err) {
      console.error("[WakeLock] Request failed:", err);
      this.emit(err);
    }
  }

  release() {
    this.wanted = false;
    if (this.sentinel) this.sentinel.release();
  }
}
