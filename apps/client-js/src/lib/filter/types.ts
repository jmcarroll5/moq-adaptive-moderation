export type FilterAction = 'NORMAL' | 'DIM' | 'BLUR' | 'BLOCK';

export type DetectionBox = {
  x: number;
  y: number;
  width: number;
  height: number;
  confidence: number;
};

export type FilterMetadata = {
  groupId: number;
  objectId: number;
  ptsUs: number | null;
  model: string;
  category: string;
  action: FilterAction;
  detections: DetectionBox[];
};
