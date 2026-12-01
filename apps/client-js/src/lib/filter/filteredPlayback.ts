const DEFAULT_PLAYBACK_DELAY = 5;
const BUFFER_CHECK_INTERVAL = 250;
const DELAY_TOLERANCE = 0.25;
const CATCHUP_PLAYBACK_RATE = 1.05;

export class FilteredPlayback {
  private intervalId: number | null = null;
  private started = false;
  private waitingForBuffer = false;

  constructor(
    private readonly video: HTMLVideoElement,
    private readonly targetDelay = DEFAULT_PLAYBACK_DELAY,
  ) {}

  start(): void {
    if (this.intervalId !== null) return;

    this.video.pause();

    this.intervalId = window.setInterval(() => {
      this.checkBuffer();
    }, BUFFER_CHECK_INTERVAL);
  }

  private checkBuffer(): void {
    const buffered = this.video.buffered;

    if (buffered.length === 0) return;

    // Use the most recent chunk
    const rangeIndex = buffered.length - 1;
    const rangeStart = buffered.start(rangeIndex);
    const liveEdge = buffered.end(rangeIndex);
    const targetTime = liveEdge - this.targetDelay;

    // Wait for video to be buffered before starting
    if (!this.started) {
      if (targetTime < rangeStart) return;

      this.video.currentTime = targetTime;
      this.started = true;
      this.resumePlayback();
      return;
    }

    // Respect manual pauses
    if (this.video.paused && !this.waitingForBuffer) return;
    if (this.video.seeking) return;

    const currentTime = this.video.currentTime;
    const currentDelay = liveEdge - currentTime;

    // if playback fell behind the newest chunk
    if (currentTime < rangeStart) {
      // if the newest chunk does not contain the target playback
      if (targetTime < rangeStart) {
        this.waitForBuffer();
        return;
      }

      // the newest chunk contains target playback
      this.video.currentTime = targetTime;
      this.resumePlayback();
      return;
    }

    // currentTime > rangeStart, meaning healthy playback

    // pause playback when it is past target playback
    if (currentDelay < this.targetDelay - DELAY_TOLERANCE) {
      this.waitForBuffer();
      return;
    }

    // resume if the playback is at or more than the target delay
    if (this.waitingForBuffer) {
      if (currentDelay < this.targetDelay) return;

      this.resumePlayback();
    }

    // if too far behind catch up
    if (currentDelay > this.targetDelay + DELAY_TOLERANCE) {
      this.video.playbackRate = CATCHUP_PLAYBACK_RATE;
    } else {
      this.video.playbackRate = 1.0;
    }
  }

  private waitForBuffer(): void {
    this.waitingForBuffer = true;
    this.video.playbackRate = 1.0;
    this.video.pause();
  }

  private resumePlayback(): void {
    this.waitingForBuffer = false;
    this.video.playbackRate = 1.0;

    this.video.play().catch(error => {
      console.error('[Filter] Playback failed:', error);
    });
  }

  stop(): void {
    if (this.intervalId !== null) {
      window.clearInterval(this.intervalId);
      this.intervalId = null;
    }

    this.video.pause();
    this.video.playbackRate = 1.0;

    this.started = false;
    this.waitingForBuffer = false;
  }
}
