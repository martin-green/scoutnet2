// Modul Statsbidragets anrop.
import { request, type Schemas } from '#lib/api/client.ts';

export type StateGrant = Schemas['StateGrant'];
export type LevelResult = Schemas['LevelResult'];
export type AnnualMeeting = Schemas['AnnualMeeting'];
export type SaveMeeting = Schemas['SaveMeeting'];

export const stateGrant = (body: string, year: number) => request<StateGrant>('GET', `/v1/bodies/${body}/state-grant?year=${year}`);
export const chooseLevel = (body: string, year: number, level: string) =>
	request<StateGrant>('PUT', `/v1/bodies/${body}/state-grant/level`, { year, level });
export const snapshot = (body: string, year: number) => request<StateGrant>('POST', `/v1/bodies/${body}/state-grant/snapshot`, { year });
export const submit = (body: string, year: number) => request<StateGrant>('POST', `/v1/bodies/${body}/state-grant/submit`, { year });
export const annualMeeting = (body: string, year: number) => request<AnnualMeeting>('GET', `/v1/bodies/${body}/annual-meeting?year=${year}`);
export const saveMeeting = (body: string, m: SaveMeeting) => request<AnnualMeeting>('PUT', `/v1/bodies/${body}/annual-meeting`, m);
export const signMeeting = (body: string, year: number) => request<AnnualMeeting>('POST', `/v1/bodies/${body}/annual-meeting/sign`, { year });
export const protocolUrl = (body: string, year: number) => `/v1/bodies/${body}/annual-meeting/protocol?year=${year}`;

export const levelLabels: Record<string, string> = { group: 'Kåren', troop: 'Avdelningar', patrol: 'Patruller' };
export const meetingLabels: Record<string, { label: string; tone: string }> = {
	none: { label: 'Inget årsmöte', tone: '' },
	draft: { label: 'Påbörjat', tone: 'accent' },
	signed: { label: 'Justerat', tone: 'green' }
};
const sek = new Intl.NumberFormat('sv-SE', { style: 'currency', currency: 'SEK', maximumFractionDigits: 0 });
export const kr = (ore: number) => sek.format(ore / 100);
