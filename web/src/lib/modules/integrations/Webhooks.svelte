<script lang="ts">
	// Webhooks: kårens system får veta när något ändras, i stället för att fråga hela tiden.
	import { ApiError, fmtDateTime } from '#lib/api/client.ts';
	import {
		createWebhook,
		eventLabels,
		pingWebhook,
		revokeWebhook,
		webhooks,
		type CreatedWebhook,
		type WebhookInfo,
		type Webhooks
	} from './api.ts';

	let { bodyKey }: { bodyKey: string } = $props();

	let data = $state<Webhooks | null>(null);
	let error = $state<string | null>(null);
	let url = $state('');
	let description = $state('');
	let chosen = $state<string[]>([]);
	let busy = $state(false);
	let created = $state<CreatedWebhook | null>(null);
	let copied = $state(false);

	const message = (e: unknown) => (e instanceof ApiError ? (e.problem?.detail ?? e.message) : String(e));
	const selectable = $derived((data?.available_events ?? []).filter((e) => e !== 'integrations.ping'));
	const endpointName = (id: string, url: string) => {
		const e = data?.endpoints.find((x) => x.id === id);
		return e ? e.description || e.url : `${url} (borttagen)`;
	};

	async function load() {
		try {
			data = await webhooks(bodyKey);
		} catch (e) {
			error = message(e);
		}
	}
	$effect(() => {
		void bodyKey;
		load();
	});

	async function create(e: SubmitEvent) {
		e.preventDefault();
		busy = true;
		error = null;
		try {
			created = await createWebhook(bodyKey, { url: url.trim(), description: description.trim(), events: chosen });
			url = '';
			description = '';
			chosen = [];
			copied = false;
			await load();
		} catch (err) {
			error = message(err);
		} finally {
			busy = false;
		}
	}

	async function ping(w: WebhookInfo) {
		error = null;
		try {
			await pingWebhook(w.id);
			// Leveransen sker i jobbkön, normalt inom en sekund.
			setTimeout(load, 800);
		} catch (err) {
			error = message(err);
		}
	}

	async function revoke(w: WebhookInfo) {
		if (!confirm(`Ta bort mottagaren ${w.url}? Inga fler händelser skickas dit.`)) return;
		try {
			await revokeWebhook(w.id);
			if (created?.info.id === w.id) created = null;
			await load();
		} catch (err) {
			error = message(err);
		}
	}

	const statusTone: Record<string, string> = { delivered: 'green', failed: 'red', pending: 'accent', cancelled: '' };
	const statusLabel: Record<string, string> = {
		delivered: 'Levererad',
		failed: 'Gavs upp',
		pending: 'Försöker igen',
		cancelled: 'Avbruten'
	};
</script>

<section class="card webhooks">
	<h2>Webhooks</h2>
	<p class="muted lead">
		Kårens system kan få ett anrop när något ändras, till exempel när en scout tas in eller byter avdelning. Anropen är
		signerade enligt <a href="https://www.standardwebhooks.com" rel="noreferrer">Standard Webhooks</a> och innehåller bara
		id:n. Systemet hämtar sedan uppgifterna med sin API-nyckel, så det ser aldrig mer än nyckeln ger.
	</p>

	{#if created}
		<div class="created" aria-live="polite">
			<p><strong>✔ Mottagaren är tillagd. Kopiera signeringsnyckeln nu</strong>, den visas inte igen.</p>
			<p class="secret">
				<span class="mono">{created.secret}</span>
				<button
					class="btn small"
					onclick={async () => {
						if (created) await navigator.clipboard.writeText(created.secret);
						copied = true;
					}}>{copied ? 'Kopierad ✔' : 'Kopiera'}</button
				>
			</p>
			<button class="btn" onclick={() => (created = null)}>Jag har sparat nyckeln</button>
		</div>
	{/if}

	{#if data && data.endpoints.length > 0}
		<table>
			<thead><tr><th>Mottagare</th><th>Händelser</th><th>Skapad</th><th></th></tr></thead>
			<tbody>
				{#each data.endpoints as w (w.id)}
					<tr>
						<td><span class="mono">{w.url}</span>{#if w.description}<div class="muted small">{w.description}</div>{/if}</td>
						<td>
							{#if w.events.length === 0}<span class="badge">Alla</span>{/if}
							{#each w.events as ev (ev)}<span class="badge blue">{eventLabels[ev] ?? ev}</span>{/each}
						</td>
						<td>{fmtDateTime(w.created_at)}{#if w.created_by}<div class="muted small">{w.created_by}</div>{/if}</td>
						<td class="row-actions">
							<button class="btn small" onclick={() => ping(w)}>Skicka test</button>
							<button class="btn ghost small" onclick={() => revoke(w)}>Ta bort</button>
						</td>
					</tr>
				{/each}
			</tbody>
		</table>
	{/if}

	<form onsubmit={create}>
		<label class="field">
			Adress
			<input class="input mono" bind:value={url} required maxlength="500" placeholder="https://kårens-system.se/scoutnet" />
		</label>
		<label class="field">
			Beskrivning
			<input class="input" bind:value={description} maxlength="80" placeholder="t.ex. Kårens Google-synk" />
		</label>
		<fieldset>
			<legend>Händelser (inget val: alla)</legend>
			{#each selectable as ev (ev)}
				<label class="check"><input type="checkbox" value={ev} bind:group={chosen} /> {eventLabels[ev] ?? ev} <span class="muted mono small">{ev}</span></label>
			{/each}
		</fieldset>
		{#if error}<p class="error">{error}</p>{/if}
		<button class="btn primary" disabled={busy || !url.trim()}>{busy ? 'Kontrollerar adressen…' : 'Lägg till mottagare'}</button>
	</form>
	<p class="muted small">🔒 Bara <code>https://</code> till adresser på internet, aldrig till interna nät. Misslyckade anrop försöks igen i upp till ett dygn.</p>

	{#if data && data.deliveries.length > 0}
		<h3>Senaste leveranserna</h3>
		<table>
			<thead><tr><th>Tid</th><th>Händelse</th><th>Mottagare</th><th>Status</th></tr></thead>
			<tbody>
				{#each data.deliveries as d (d.id)}
					<tr>
						<td>{fmtDateTime(d.created_at)}</td>
						<td>{eventLabels[d.event] ?? d.event}</td>
						<td class="small">{endpointName(d.endpoint_id, d.endpoint_url)}</td>
						<td>
							<span class="badge {statusTone[d.status]}">{statusLabel[d.status] ?? d.status}</span>
							<span class="muted small">
								{d.response_status ? `HTTP ${d.response_status}` : ''}{d.duration_ms != null ? ` · ${d.duration_ms} ms` : ''}{d.attempts > 1 ? ` · ${d.attempts} försök` : ''}
							</span>
							{#if d.last_error && d.status !== 'delivered'}<div class="muted small">{d.last_error}</div>{/if}
						</td>
					</tr>
				{/each}
			</tbody>
		</table>
	{/if}
</section>

<style>
	.webhooks {
		margin-top: var(--space-4);
	}
	.lead {
		max-width: 760px;
	}
	table {
		width: 100%;
		border-collapse: collapse;
		font-size: 0.9rem;
		margin-bottom: var(--space-3);
	}
	th {
		text-align: left;
		color: var(--muted);
		font-weight: 600;
		padding: 6px 8px;
		border-bottom: 1px solid var(--border);
	}
	td {
		padding: 8px;
		border-bottom: 1px solid var(--border);
		vertical-align: top;
		overflow-wrap: anywhere;
	}
	td .badge {
		margin: 0 4px 4px 0;
	}
	.row-actions {
		white-space: nowrap;
	}
	form {
		display: flex;
		flex-direction: column;
		gap: var(--space-3);
		align-items: flex-start;
		max-width: 560px;
	}
	.field {
		display: flex;
		flex-direction: column;
		gap: 4px;
		width: 100%;
		font-size: 0.88rem;
		color: var(--muted);
	}
	.field .input {
		color: var(--text);
	}
	fieldset {
		border: 1px solid var(--border);
		border-radius: var(--radius-control);
		padding: var(--space-2) var(--space-3);
		width: 100%;
		box-sizing: border-box;
	}
	legend {
		font-size: 0.88rem;
		color: var(--muted);
		padding: 0 4px;
	}
	.check {
		display: flex;
		align-items: center;
		gap: 6px;
		font-size: 0.9rem;
		padding: 3px 0;
	}
	.created {
		border: 2px solid var(--sn-green);
		border-radius: var(--radius-control);
		padding: var(--space-3);
		margin-bottom: var(--space-3);
	}
	.secret {
		display: flex;
		align-items: center;
		gap: var(--space-2);
		flex-wrap: wrap;
		overflow-wrap: anywhere;
	}
	.secret .mono {
		background: var(--sn-accent-50);
		padding: 2px 6px;
		border-radius: 4px;
	}
	.small {
		font-size: 0.82rem;
	}
	.error {
		color: var(--sn-red);
		margin: 0;
	}
</style>
