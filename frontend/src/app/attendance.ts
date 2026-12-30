export type Status = 'available' | 'unknown' | 'unavailable';
export type Answer = Status | null;

export interface Member {
  user_id: string;
  name: string;
  status: Answer;
}

export const attendanceLabels: Record<Status, string> = {
  available: 'Dabei', unknown: 'Noch unsicher', unavailable: 'Kann nicht',
};
