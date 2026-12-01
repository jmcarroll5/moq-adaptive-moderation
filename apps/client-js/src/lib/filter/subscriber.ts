import { FilterType, FullTrackName, GroupOrder, MoqtObject, Tuple } from 'moqtail';

import { MOQtailClient } from 'moqtail/client';
import { RequestError } from 'moqtail/model';
import type { FilterMetadata } from './types';

const FILTER_TRACK_NAME = 'filter';

export type FilterSubscription = {
  requestId: bigint;
  stop: () => Promise<void>;
};

export async function subscribeToFilter(
  client: MOQtailClient,
  namespace: Tuple,
  onMetadata: (metadata: FilterMetadata) => void,
): Promise<FilterSubscription> {

  const fullTrackName = FullTrackName
    .tryNew(namespace, new TextEncoder().encode(FILTER_TRACK_NAME));

  // Subscribe to filter track
  const result = await client.subscribe({
    fullTrackName,
    groupOrder: GroupOrder.Original,
    filterType: FilterType.LatestObject,
    forward: true,
    priority: 0,
  });

  if (result instanceof RequestError) {
    throw new Error(`Filter subscription failed: ${result.reasonPhrase.phrase}`);
  }

  console.info('[Filter] Subscribed:', fullTrackName.toString());

  const reader = result.stream.getReader();

  // Start reading metadata
  const processing = readFilterMetadata(reader, onMetadata);

  return {
    requestId: result.requestId,
    async stop() {
      try {
        await client.unsubscribe(result.requestId);
      } finally {
        await reader.cancel().catch(() => {});
        await processing;
      }
    },
  };
}

async function readFilterMetadata(
  reader: ReadableStreamDefaultReader<MoqtObject>,
  onMetadata: (metadata: FilterMetadata) => void,
): Promise<void> {

  const decoder = new TextDecoder('utf-8', { fatal: true });

  try {
    for (let result = await reader.read(); !result.done; result = await reader.read()) {
      const object = result.value;

      // Ignore status objects and empty payloads.
      if (object.hasStatus() || !object.payload?.length) {
        continue;
      }

      try {
        const metadata = JSON.parse(decoder.decode(object.payload)) as FilterMetadata;

        // Validate
        if (!Number.isSafeInteger(metadata.groupId) ||
          !Number.isSafeInteger(metadata.objectId) ||
          metadata.groupId < 0 ||
          metadata.objectId < 0) {
          console.warn('[Filter] Invalid metadata IDs');
          continue;
        }
        if (BigInt(metadata.groupId) !== object.groupId || BigInt(metadata.objectId) !== object.objectId) {
          console.warn('[Filter] Object ID mismatch', {
            metadata,
            transportGroup: object.groupId,
            transportObject: object.objectId,
          });
          continue;
        }

        onMetadata(metadata);
      } catch (error) {
        console.error('[Filter] Invalid metadata payload', error);
      }
    }
  } catch (error) {
    console.error('[Filter] Stream error', error);
  } finally {
    reader.releaseLock();
  }
}
