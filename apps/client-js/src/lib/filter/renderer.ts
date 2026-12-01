import type { FilterMetadata } from '@/lib/filter/types.ts';

export class FilterRenderer {
  private readonly context: CanvasRenderingContext2D;

  constructor(private readonly canvas: HTMLCanvasElement) {
    const context = canvas.getContext('2d');

    if (!context) {
      throw new Error('Failed to initialize canvas context');
    }

    this.context = context;
  }

  render(video: HTMLVideoElement, metadata: FilterMetadata | undefined): void {
    const width = video.videoWidth;
    const height = video.videoHeight;

    // validate dimensions
    if (width === 0 || height === 0) return;

    // match canvas resolution
    if (this.canvas.width !== width || this.canvas.height !== height) {
      this.canvas.width = width;
      this.canvas.height = height;
    }

    // blur whole frame if metadata is missing
    if (!metadata) {
      this.blurRegion(video, 0, 0, width, height);
      return;
    }

    // draw current frame
    this.context.drawImage(video, 0, 0, width, height);

    // blur the detected boxes
    if (metadata.action === 'BLUR') {
      for (const detection of metadata.detections) {
        this.blurRegion(
          video,
          detection.x * width,
          detection.y * height,
          detection.width * width,
          detection.height * height,
        );
      }
    }
  }

  private blurRegion(
    video: HTMLVideoElement,
    x: number,
    y: number,
    width: number,
    height: number,
  ): void {

    this.context.save();

    try {
      this.context.beginPath();
      this.context.rect(x, y, width, height);
      this.context.clip();

      this.context.filter = 'blur(30px)';

      this.context.drawImage(video, 0, 0, this.canvas.width, this.canvas.height);
    } finally {
      this.context.restore();
    }
  }

  clear(): void {
    this.context.clearRect(0, 0, this.canvas.width, this.canvas.height);
  }
}
