// Modul Aktiviteters anrop.
import { request, type Schemas } from '#lib/api/client.ts';

export type ActivityRow = Schemas['ActivityRow'];
export type ActivityDetail = Schemas['ActivityDetail'];
export type ParticipantRow = Schemas['ParticipantRow'];
export type MyActivity = Schemas['MyActivity'];
export type NewActivity = Schemas['NewActivity'];

export const activities = (tab: 'mine' | 'for_you' | 'all', q = '') =>
	request<ActivityRow[]>('GET', `/v1/activities?tab=${tab}${q ? `&q=${encodeURIComponent(q)}` : ''}`);
export const activity = (id: string) => request<ActivityDetail>('GET', `/v1/activities/${id}`);
export const register = (id: string, person_id: string, food: string, session_ids: string[]) =>
	request<ActivityDetail>('POST', `/v1/activities/${id}/registrations`, { person_id, food, session_ids });
export const cancel = (id: string, person: string) => request<ActivityDetail>('DELETE', `/v1/activities/${id}/registrations/${person}`);
export const personActivities = (person: string) => request<MyActivity[]>('GET', `/v1/people/${person}/activities`);
export const organized = (body: string) => request<ActivityRow[]>('GET', `/v1/bodies/${body}/activities`);
export const createActivity = (body: string, a: NewActivity) => request<ActivityDetail>('POST', `/v1/bodies/${body}/activities`, a);
export const participants = (id: string) => request<ParticipantRow[]>('GET', `/v1/activities/${id}/participants`);
export const checkIn = (id: string, person: string, checked_in: boolean) =>
	request<void>('PUT', `/v1/activities/${id}/participants/${person}/check-in`, { checked_in });

export const kindLabels: Record<string, string> = { hike: 'Hajk', camp: 'Läger', course: 'Kurs', event: 'Evenemang' };
export const statusLabels: Record<string, { label: string; tone: string }> = {
	registered: { label: 'Anmäld', tone: 'green' },
	waitlist: { label: 'Väntelista', tone: 'accent' },
	cancelled: { label: 'Avanmäld', tone: '' }
};
const sek = new Intl.NumberFormat('sv-SE', { style: 'currency', currency: 'SEK', maximumFractionDigits: 0 });
export const kr = (ore: number) => (ore === 0 ? 'Gratis' : sek.format(ore / 100));
const day = new Intl.DateTimeFormat('sv-SE', { weekday: 'short', day: 'numeric', month: 'short' });
const time = new Intl.DateTimeFormat('sv-SE', { hour: '2-digit', minute: '2-digit' });
export function when(start: string, end: string): string {
	const a = new Date(start);
	const b = new Date(end);
	return a.toDateString() === b.toDateString()
		? `${day.format(a)} ${time.format(a)}–${time.format(b)}`
		: `${day.format(a)} – ${day.format(b)}`;
}
