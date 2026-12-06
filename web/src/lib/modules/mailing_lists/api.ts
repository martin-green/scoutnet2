// Modul E-postlistors anrop.
import { request, type Schemas } from '#lib/api/client.ts';

export type ListInfo = Schemas['ListInfo'];
export type Preview = Schemas['Preview'];
export type Recipient = Schemas['Recipient'];
export type MessageSummary = Schemas['MessageSummary'];
export type MessageDetail = Schemas['MessageDetail'];
export type ArchiveItem = Schemas['ArchiveItem'];
export type Draft = { lists: string[]; subject: string; body: string; category: string; preview_for?: number };

export const mailLists = (body: string) => request<ListInfo[]>('GET', `/v1/bodies/${body}/mail/lists`);
export const createList = (body: string, req: { name: string; query: string; audience: string }) =>
	request<ListInfo>('POST', `/v1/bodies/${body}/mail/lists`, req);
export const deleteList = (id: string) => request<void>('DELETE', `/v1/mail/lists/${id}`);
export const previewMessage = (body: string, d: Draft) => request<Preview>('POST', `/v1/bodies/${body}/mail/preview`, d);
export const sendMessage = (body: string, d: Draft & { attachments: { filename: string; data: string }[]; test: boolean }) =>
	request<MessageSummary>('POST', `/v1/bodies/${body}/mail/messages`, d);
export const messages = (body: string) => request<MessageSummary[]>('GET', `/v1/bodies/${body}/mail/messages`);
export const message = (id: string) => request<MessageDetail>('GET', `/v1/mail/messages/${id}`);
export const archive = (person: string) => request<ArchiveItem[]>('GET', `/v1/people/${person}/mail`);
export const attachmentUrl = (message: string, attachment: string) => `/v1/mail/messages/${message}/attachments/${attachment}`;

export const audienceLabels: Record<string, string> = {
	member: 'Medlemmen',
	guardians: 'Vårdnadshavare',
	both: 'Medlemmen eller vårdnadshavare'
};
export const categoryLabels: Record<string, string> = {
	information: 'Information',
	kallelse: 'Kallelse',
	nyhetsbrev: 'Nyhetsbrev'
};

/** Filen som base64 (utan `data:`-prefix). */
export function readBase64(file: File): Promise<string> {
	return new Promise((resolve, reject) => {
		const r = new FileReader();
		r.onload = () => resolve(String(r.result).split(',')[1] ?? '');
		r.onerror = () => reject(r.error);
		r.readAsDataURL(file);
	});
}
