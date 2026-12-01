import type { Tuple } from 'moqtail';
import type { MOQtailClient } from 'moqtail/client';
import { subscribeToFilter, type FilterSubscription } from './subscriber';
import { FilterMetadataBuffer } from './metadataBuffer';
import type { FilterMetadata } from './types';
import { FilteredPlayback } from './filteredPlayback';
import { FilterRenderer } from './renderer';

export class FilterSession {
  private subscription: FilterSubscription | null = null;
  private readonly metadataBuffer = new FilterMetadataBuffer();
  private video: HTMLVideoElement | null = null;
  private frameCallbackId: number | null = null;
  private playback: FilteredPlayback | null = null;
  private renderer: FilterRenderer | null = null;

  get isActive(): boolean {
    return this.subscription !== null;
  }

  startDelayedPlayback(video: HTMLVideoElement): void {
    if (!this.isActive || this.playback) return;

    this.playback = new FilteredPlayback(video);
    this.playback.start();
  }

  attachRenderer(canvas: HTMLCanvasElement): void {
    this.renderer = new FilterRenderer(canvas);
  }

  async start(client: MOQtailClient, namespace: Tuple): Promise<void> {
    if (this.subscription) return;

    this.subscription = await subscribeToFilter(client, namespace, metadata => {
      this.metadataBuffer.add(metadata);

      console.log('[Filter] Received metadata:', metadata);
      console.log('[Filter] Buffer size:', this.metadataBuffer.size);
    });
  }

  getMetadata(ptsUs: number): FilterMetadata | undefined {
    return this.metadataBuffer.get(ptsUs);
  }

  startFrameMatching(video: HTMLVideoElement): void {
    if (!this.subscription || this.video) return;

    this.video = video;

    const onFrame: VideoFrameRequestCallback = (_, frame) => {
      // get current frame pts then metadata
      const ptsUs = Math.round(frame.mediaTime * 1_000_000);
      const metadata = this.getMetadata(ptsUs);
      // validate
      if (metadata) {
        console.log('[Filter] Matched frame:', metadata);
      } else {
        console.warn('[Filter] Missing metadata:', ptsUs);
      }
      // Render the current video frame.
      this.renderer?.render(video, metadata);

      // remove all expired metadata
      this.metadataBuffer.removeBefore(ptsUs);

      // next frame
      this.frameCallbackId = video.requestVideoFrameCallback(onFrame);
    };

    // start callback
    this.frameCallbackId = video.requestVideoFrameCallback(onFrame);
  }

  private stopFrameMatching(): void {
    if (this.video && this.frameCallbackId !== null) {
      this.video.cancelVideoFrameCallback(this.frameCallbackId);
    }

    this.frameCallbackId = null;
    this.video = null;
  }

  async stop(): Promise<void> {
    this.stopFrameMatching();

    this.renderer?.clear();
    this.renderer = null;

    this.playback?.stop();
    this.playback = null;

    try {
      await this.subscription?.stop();
    } finally {
      this.subscription = null;
      this.metadataBuffer.clear();
    }
  }
}
