<script lang="ts">
	// Modul Aktiviteter för arrangören: enhetens arrangemang, nytt arrangemang och deltagarlistan med
	// specialkost och incheckning. Deltagarnas egen lista finns under Arrangemang på Min profil.
	import { ApiError } from '#lib/api/client.ts';
	import { checkIn, createActivity, kindLabels, kr, organized, participants, statusLabels, when, type ActivityRow, type ParticipantRow } from '#lib/modules/activities/api.ts';
	import type { PageProps } from './$types';

	let { data }: PageProps = $props();
	const body = $derived(data.body);
	const key = $derived(`${body.kind}-${body.number}`);

	let rows = $state<ActivityRow[]>([]);
	let error = $state<string | null>(null);
	let open = $state<ActivityRow | null>(null);
	let parts = $state<ParticipantRow[]>([]);
	let creating = $state(false);
	let busy = $state(false);

	const message = (e: unknown) => (e instanceof ApiError ? (e.problem?.detail ?? e.message) : String(e));
	async function load() {
		try {
			rows = await organized(key);
		} catch (e) {
			error = message(e);
		}
	}
	$effect(() => {
		void key;
		load();
	});

	async function show(r: ActivityRow) {
		open = r;
		parts = await participants(r.id);
	}
	async function toggle(p: ParticipantRow) {
		if (!open) return;
		await checkIn(open.id, p.person_id, !p.checked_in_at);
		parts = await participants(open.id);
	}

	// Nytt arrangemang
	const local = (d: Date) => new Date(d.getTime() - d.getTimezoneOffset() * 60000).toISOString().slice(0, 16);
	const inDays = (n: number, h = 10) => {
		const d = new Date();
		d.setDate(d.getDate() + n);
		d.setHours(h, 0, 0, 0);
		return local(d);
	};
	let f = $state({
		name: '',
		kind: 'hike',
		description: '',
		location: '',
		starts_at: inDays(21),
		ends_at: inDays(22, 14),
		closes_at: inDays(14, 23),
		capacity: '' as string | number,
		fee: 0,
		troop_types: '',
		cancel_from: '',
		cancel_pct: 50
	});
	async function create(e: SubmitEvent) {
		e.preventDefault();
		busy = true;
		error = null;
		try {
			await createActivity(key, {
				name: f.name,
				kind: f.kind,
				description: f.description,
				location: f.location,
				starts_at: new Date(f.starts_at).toISOString(),
				ends_at: new Date(f.ends_at).toISOString(),
				closes_at: new Date(f.closes_at).toISOString(),
				capacity: f.capacity === '' ? null : Number(f.capacity),
				fee_ore: Math.round(Number(f.fee) * 100),
				target_troop_types: f.troop_types.split(',').map((s) => s.trim()).filter(Boolean),
				target_roles: [],
				cancellation: f.cancel_from ? [{ from: f.cancel_from, fee_pct: Number(f.cancel_pct) }] : [],
				sessions: []
			});
			creating = false;
			f.name = '';
			await load();
		} catch (err) {
			error = message(err);
		} finally {
			busy = false;
		}
	}
	const checkedIn = $derived(parts.filter((p) => p.checked_in_at).length);
	const food = $derived(parts.filter((p) => p.status === 'registered' && p.food));
</script>

<header class="head">
	<h1>Arrangemang <span class="muted">– {body.name}</span></h1>
	<button class="btn primary" onclick={() => (creating = !creating)}>{creating ? 'Stäng' : 'Nytt arrangemang'}</button>
</header>
<p class="muted">Arrangemang som {body.name} ordnar. Deltagarna anmäler sig själva och sina barn under <a href="/mig">Min profil → Arrangemang</a>.</p>

{#if error}<p class="card error" role="alert">{error}</p>{/if}

{#if creating}
	<form class="card form" onsubmit={create}>
		<label class="field wide">Namn<input class="input" bind:value={f.name} required maxlength="120" /></label>
		<label class="field">Typ<select class="input" bind:value={f.kind}>{#each Object.entries(kindLabels) as [k, l] (k)}<option value={k}>{l}</option>{/each}</select></label>
		<label class="field">Plats<input class="input" bind:value={f.location} /></label>
		<label class="field">Börjar<input class="input" type="datetime-local" bind:value={f.starts_at} required /></label>
		<label class="field">Slutar<input class="input" type="datetime-local" bind:value={f.ends_at} required /></label>
		<label class="field">Anmälan stänger<input class="input" type="datetime-local" bind:value={f.closes_at} required /></label>
		<label class="field">Platser (tomt: obegränsat)<input class="input" type="number" min="1" bind:value={f.capacity} /></label>
		<label class="field">Avgift (kr)<input class="input" type="number" min="0" bind:value={f.fee} /></label>
		<label class="field">Grenar (t.ex. sparare, upptackare)<input class="input" bind:value={f.troop_types} placeholder="Alla" /></label>
		<label class="field">Avbokningsavgift från<input class="input" type="date" bind:value={f.cancel_from} /></label>
		<label class="field">… procent<input class="input" type="number" min="0" max="100" bind:value={f.cancel_pct} /></label>
		<label class="field wide">Beskrivning<textarea class="input" rows="3" bind:value={f.description}></textarea></label>
		<div class="wide"><button class="btn primary" disabled={busy || !f.name.trim()}>Skapa</button></div>
	</form>
{/if}

<section class="card">
	{#if rows.length === 0}
		<p class="muted">Inga arrangemang ännu.</p>
	{:else}
		<table>
			<thead><tr><th>Arrangemang</th><th>När</th><th class="num">Anmälda</th><th class="num">Väntelista</th><th class="num">Avgift</th></tr></thead>
			<tbody>
				{#each rows as r (r.id)}
					<tr class:past={r.is_past}>
						<td><button class="link" onclick={() => show(r)}>{r.name}</button> <span class="muted small">{kindLabels[r.kind]}</span></td>
						<td>{when(r.starts_at, r.ends_at)}</td>
						<td class="num">{r.registered}{r.capacity ? ` / ${r.capacity}` : ''}</td>
						<td class="num">{r.waitlist || ''}</td>
						<td class="num">{kr(r.fee_ore)}</td>
					</tr>
				{/each}
			</tbody>
		</table>
	{/if}
</section>

{#if open}
	<section class="card">
		<div class="row"><h2>{open.name}</h2><button class="btn ghost small" onclick={() => (open = null)} aria-label="Stäng">✕</button></div>
		<p class="muted">{parts.filter((p) => p.status === 'registered').length} anmälda · {checkedIn} incheckade · {parts.filter((p) => p.status === 'waitlist').length} på väntelistan</p>
		{#if food.length}
			<p><strong>Specialkost:</strong> {food.map((p) => `${p.name} (${p.food})`).join(', ')}</p>
		{/if}
		<table>
			<thead><tr><th>Deltagare</th><th>Enhet</th><th>Status</th><th>Pass</th><th>Incheckning</th></tr></thead>
			<tbody>
				{#each parts as p (p.person_id)}
					{@const st = statusLabels[p.status]}
					<tr>
						<td>{p.name} <span class="muted small">{p.age} år</span>{#if p.food}<div class="small">🍽 {p.food}</div>{/if}</td>
						<td>{p.unit ?? ''}</td>
						<td><span class="badge {st.tone}">{st.label}</span>{#if p.cancel_fee_ore}<div class="small muted">avbokningsavgift {kr(p.cancel_fee_ore)}</div>{/if}</td>
						<td class="small">{p.sessions.join(', ')}</td>
						<td>{#if p.status === 'registered'}<label class="check"><input type="checkbox" checked={!!p.checked_in_at} onchange={() => toggle(p)} /> På plats</label>{/if}</td>
					</tr>
				{/each}
			</tbody>
		</table>
	</section>
{/if}

<style>
	h1 .muted {
		font-weight: 400;
	}
	.head,
	.row {
		display: flex;
		justify-content: space-between;
		align-items: center;
		gap: var(--space-3);
		flex-wrap: wrap;
	}
	section.card,
	.form {
		margin-bottom: var(--space-4);
	}
	h2 {
		margin: 0;
	}
	.form {
		display: grid;
		grid-template-columns: repeat(auto-fill, minmax(200px, 1fr));
		gap: var(--space-3);
	}
	.wide {
		grid-column: 1 / -1;
	}
	.field {
		display: flex;
		flex-direction: column;
		gap: 4px;
		font-size: 0.88rem;
		color: var(--muted);
	}
	.field .input {
		color: var(--text);
	}
	table {
		width: 100%;
		border-collapse: collapse;
		font-size: 0.9rem;
	}
	th {
		text-align: left;
		color: var(--muted);
		font-weight: 600;
		padding: 6px 8px;
		border-bottom: 1px solid var(--border);
	}
	td {
		padding: 6px 8px;
		border-bottom: 1px solid var(--border);
		vertical-align: top;
	}
	tr.past {
		opacity: 0.6;
	}
	.num {
		text-align: right;
		white-space: nowrap;
	}
	.link {
		all: unset;
		cursor: pointer;
		color: var(--primary);
		font-weight: 600;
	}
	.link:hover,
	.link:focus-visible {
		text-decoration: underline;
	}
	.check {
		display: flex;
		gap: 6px;
		align-items: center;
	}
	.error {
		color: var(--sn-red);
	}
	.small {
		font-size: 0.82rem;
	}
</style>
