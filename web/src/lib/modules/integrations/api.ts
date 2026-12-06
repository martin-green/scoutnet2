// Modul Integrationers anrop för webhooks.
import { request, type Schemas } from '#lib/api/client.ts';

export type Webhooks = Schemas['Webhooks'];
export type WebhookInfo = Schemas['WebhookInfo'];
export type CreatedWebhook = Schemas['CreatedWebhook'];

export const webhooks = (body: string) => request<Webhooks>('GET', `/v1/bodies/${body}/webhooks`);
export const createWebhook = (body: string, req: Schemas['CreateWebhook']) =>
	request<CreatedWebhook>('POST', `/v1/bodies/${body}/webhooks`, req);
export const revokeWebhook = (id: string) => request<void>('DELETE', `/v1/webhooks/${id}`);
export const pingWebhook = (id: string) => request<void>('POST', `/v1/webhooks/${id}/ping`);

export const eventLabels: Record<string, string> = {
	'member.joined': 'Ny medlem',
	'member.left': 'Medlemskap avslutat',
	'placement.changed': 'Byte av avdelning eller patrull',
	'attendance.recorded': 'Närvaro registrerad',
	'integrations.ping': 'Testhändelse'
};
