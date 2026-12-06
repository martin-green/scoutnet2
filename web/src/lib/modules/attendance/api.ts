// Modul Närvaros egna anrop för fliken i personkortet.
import { request, type Schemas } from '#lib/api/client.ts';

export type PersonAttendance = Schemas['PersonAttendance'];

export const personAttendance = (personId: string, term?: number) =>
	request<PersonAttendance>('GET', `/v1/people/${personId}/attendance${term ? `?term=${term}` : ''}`);
