// Modul Faktureringens anrop.
import { request, type Schemas } from '#lib/api/client.ts';

export type FeeRow = Schemas['FeeRow'];
export type RunPreview = Schemas['RunPreview'];
export type RunInfo = Schemas['RunInfo'];
export type InvoiceRow = Schemas['InvoiceRow'];
export type ImportResult = Schemas['ImportResult'];
export type ReturnScan = Schemas['ReturnScan'];

const t = (term?: string) => (term ? `?term=${encodeURIComponent(term)}` : '');

export const fees = (body: string, term?: string) => request<FeeRow[]>('GET', `/v1/bodies/${body}/billing/fees${t(term)}`);
export const setFee = (body: string, req: { term: string; label: string; fee_group: string | null; amount_ore: number }) =>
	request<FeeRow>('PUT', `/v1/bodies/${body}/billing/fees`, req);
export const preview = (body: string, term?: string) => request<RunPreview>('GET', `/v1/bodies/${body}/billing/preview${t(term)}`);
export const createRun = (body: string, term: string) => request<RunInfo>('POST', `/v1/bodies/${body}/billing/runs`, { term });
export const runs = (body: string) => request<RunInfo[]>('GET', `/v1/bodies/${body}/billing/runs`);
export const invoices = (body: string, term?: string) => request<InvoiceRow[]>('GET', `/v1/bodies/${body}/billing/invoices${t(term)}`);
export const personInvoices = (person: string) => request<InvoiceRow[]>('GET', `/v1/people/${person}/invoices`);
export const pdfUrl = (invoice: string) => `/v1/billing/invoices/${invoice}/pdf`;
export const demoBgmax = (body: string) => request<{ filename: string; content: string }>('POST', `/v1/bodies/${body}/billing/demo-bgmax`);
export const importBgmax = (filename: string, content: string) => request<ImportResult>('POST', '/v1/billing/bgmax', { filename, content });
export const scanReturn = (code: string) => request<ReturnScan>('POST', '/v1/billing/return-mail', { code });
export const undoReturn = (id: string) => request<void>('DELETE', `/v1/billing/return-mail/${id}`);
export const returns = () => request<ReturnScan[]>('GET', '/v1/billing/return-mail');

export const channelLabels: Record<string, string> = { post: 'Post', email: 'E-post', efaktura: 'E-faktura', kivra: 'Kivra' };
export const invoiceStatus: Record<string, { label: string; tone: string }> = {
	open: { label: 'Obetald', tone: 'accent' },
	paid: { label: 'Betald', tone: 'green' },
	credited: { label: 'Krediterad', tone: '' }
};
const sek = new Intl.NumberFormat('sv-SE', { style: 'currency', currency: 'SEK', maximumFractionDigits: 0 });
export const kr = (ore: number) => sek.format(ore / 100);
