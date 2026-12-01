// Modul Märkens anrop.
import { request, type Schemas } from '#lib/api/client.ts';

export type ProgramMap = Schemas['ProgramMap'];
export type ProgramStep = Schemas['Step'];
export type TroopProgram = Schemas['TroopProgram'];
export type PersonProgram = Schemas['PersonProgram'];

const termQuery = (term?: string) => (term ? `?term=${encodeURIComponent(term)}` : '');

export const troopProgram = (troop: string, term?: string) =>
	request<TroopProgram>('GET', `/v1/bodies/${troop}/program${termQuery(term)}`);
export const progressAction = (
	troop: string,
	body: { person_ids: string[]; step_id: string; action: 'complete' | 'approve' | 'undo' },
	term?: string
) => request<TroopProgram>('POST', `/v1/bodies/${troop}/program/progress${termQuery(term)}`, body);
export const setMeetingSteps = (meeting: string, step_ids: string[]) =>
	request<{ step_ids: string[] }>('PUT', `/v1/meetings/${meeting}/program-steps`, { step_ids });
export const personProgram = (person: string) => request<PersonProgram>('GET', `/v1/people/${person}/program`);
export const reportStep = (person: string, step_id: string) =>
	request<PersonProgram>('POST', `/v1/people/${person}/program/report`, { step_id });
export const withdrawReport = (person: string, step: string) =>
	request<PersonProgram>('DELETE', `/v1/people/${person}/program/report/${step}`);

export const completionLabels: Record<string, string> = {
	attendance: 'Närvaro på mötet räcker',
	leader: 'Ledaren godkänner'
};
export const sourceLabels: Record<string, string> = {
	attendance: 'från mötet',
	leader: 'av ledaren',
	scout: 'anmält av scouten'
};
