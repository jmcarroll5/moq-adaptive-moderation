// detects when the video playback moves backwards more than 100ms and marks the timestamp
export interface LoopMarker {
  loopNumber: number;
  startPtsUs: number;
}

export class ExperimentPublisher {
  private previousPosition: number | null = null;
  private loopNumber = 0;
  private pendingMarker: LoopMarker | null = null;

  observeFrame(position: number, ptsUs: number): void {
    if (this.previousPosition !== null && position + 0.1 < this.previousPosition) {
      this.loopNumber++;

      this.pendingMarker = {
        loopNumber: this.loopNumber,
        startPtsUs: ptsUs,
      };
    }

    this.previousPosition = position;
  }

  takeMarker(ptsUs: number): LoopMarker | null {
    if (this.pendingMarker?.startPtsUs !== ptsUs)
      return null;

    const marker = this.pendingMarker;
    this.pendingMarker = null;

    return marker;
  }
}