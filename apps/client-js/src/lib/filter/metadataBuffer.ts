import type { FilterMetadata } from './types';

const DEFAULT_RETENTION_SECONDS = 15;

export class FilterMetadataBuffer {
  private metadata = new Map<number, FilterMetadata>();
  private readonly retentionUs: number;
  private latestPtsUs: number | null = null;

  constructor(retentionSeconds = DEFAULT_RETENTION_SECONDS) {
    this.retentionUs = retentionSeconds * 1_000_000;
  }

  // maps metadata with timestamp
  add(metadata: FilterMetadata): void {
    if (metadata.ptsUs === null) return;

    // Update the latest timestamp
    if (this.latestPtsUs === null || metadata.ptsUs > this.latestPtsUs) {
      this.latestPtsUs = metadata.ptsUs;
    }

    // store metadata
    this.metadata.set(metadata.ptsUs, metadata);
    // remove metadata outside the retention window
    this.removeBefore(this.latestPtsUs - this.retentionUs);
  }

  get(ptsUs: number): FilterMetadata | undefined {
    return this.metadata.get(ptsUs);
  }

  remove(ptsUs: number): void {
    this.metadata.delete(ptsUs);
  }

  removeBefore(currentPtsUs: number): void {
    this.metadata.forEach((_, storedPtsUs) => {
      if (storedPtsUs < currentPtsUs) {
        this.metadata.delete(storedPtsUs);
      }
    });
  }

  clear(): void {
    this.metadata.clear();
    this.latestPtsUs = null;
  }

  get size(): number {
    return this.metadata.size;
  }
}
