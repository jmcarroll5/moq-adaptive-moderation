export class VideoFileSource {
  private readonly video = document.createElement('video');
  private url: string | null = null;
  private stream: MediaStream | null = null;

  async start(file: File): Promise<MediaStream> {
    this.url = URL.createObjectURL(file);

    this.video.src = this.url;
    this.video.loop = true;
    this.video.muted = true;
    this.video.playsInline = true;

    try {
      await this.video.play();

      const video = this.video as HTMLVideoElement & {
        captureStream(): MediaStream;
      };

      this.stream = video.captureStream();

      if (this.stream.getVideoTracks().length === 0) {
        throw new Error('No video track found in file');
      }

      return this.stream;
    } catch (error) {
      this.stop();
      throw error;
    }
  }

  get width(): number {
    return this.video.videoWidth;
  }

  get height(): number {
    return this.video.videoHeight;
  }

  get currentTime(): number {
    return this.video.currentTime;
  }

  stop(): void {
    this.video.pause();

    this.stream?.getTracks().forEach(track => track.stop());
    this.stream = null;

    this.video.removeAttribute('src');
    this.video.load();

    if (this.url !== null) {
      URL.revokeObjectURL(this.url);
      this.url = null;
    }
  }
}
