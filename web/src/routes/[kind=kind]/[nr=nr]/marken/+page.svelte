<script lang="ts">
	// Modul Märken för en avdelning: väntande godkännanden, kartan, avprickning och terminens möten.
	import { ApiError, fmtShort, shiftTerm, termKey } from '#lib/api/client.ts';
	import ProgramMap, { type StepState } from '#lib/modules/program/ProgramMap.svelte';
	import {
		completionLabels,
		progressAction,
		setMeetingSteps,
		sourceLabels,
		troopProgram,
		type TroopProgram
	} from '#lib/modules/program/api.ts';
	import type { PageProps } from './$types';

	let { data }: PageProps = $props();
	const body = $derived(data.body);
	const key = $derived(`${body.kind}-${body.number}`);

	let term = $state<string | undefined>(undefined);
	let prog = $state<TroopProgram | null>(null);
	let error = $state<string | null>(null);
	let busy = $state(false);
	let selected = $state<string | null>(null);
	let chosen = $state<string[]>([]);
	let editing = $state<string | null>(null);
	let editSteps = $state<string[]>([]);

	const message = (e: unknown) => (e instanceof ApiError ? (e.problem?.detail ?? e.message) : String(e));

	$effect(() => {
		const k = key;
		const t = term;
		let current = true;
		error = null;
		troopProgram(k, t)
			.then((p) => {
				if (!current) return;
				prog = p;
				selected ??= p.map?.steps[0]?.id ?? null;
			})
			.catch((e) => current && (error = message(e)));
		return () => (current = false);
	});

	async function act(person_ids: string[], step_id: string, action: 'complete' | 'approve' | 'undo') {
		busy = true;
		error = null;
		try {
			prog = await progressAction(key, { person_ids, step_id, action }, term);
			chosen = [];
		} catch (e) {
			error = message(e);
		} finally {
			busy = false;
		}
	}

	async function saveMeeting(meetingId: string) {
		busy = true;
		error = null;
		try {
			await setMeetingSteps(meetingId, editSteps);
			editing = null;
			prog = await troopProgram(key, term);
		} catch (e) {
			error = message(e);
		} finally {
			busy = false;
		}
	}

	const map = $derived(prog?.map ?? null);
	const steps = $derived(Object.fromEntries((map?.steps ?? []).map((s) => [s.id, s])));
	const badges = $derived(Object.fromEntries((map?.badges ?? []).map((b) => [b.id, b])));
	const total = $derived(prog?.scouts.length ?? 0);
	const doneCount = (stepId: string) => prog?.scouts.filter((s) => s.done.includes(stepId)).length ?? 0;
	const counts = $derived(Object.fromEntries((map?.steps ?? []).map((s) => [s.id, `${doneCount(s.id)}/${total}`])));
	// På avdelningens karta är ett steg "klart" när alla scouter har gjort det, och "öppet" när någon har det.
	const states = $derived.by(() => {
		const out: Record<string, StepState> = {};
		for (const s of map?.steps ?? []) {
			const n = doneCount(s.id);
			out[s.id] = total > 0 && n === total ? 'done' : n > 0 ? 'open' : 'locked';
		}
		return out;
	});
	const step = $derived(selected ? steps[selected] : undefined);
	const pendingByStep = $derived.by(() => {
		const out = new Map<string, NonNullable<typeof prog>['pending']>();
		for (const p of prog?.pending ?? []) out.set(p.step_id, [...(out.get(p.step_id) ?? []), p]);
		return [...out.entries()];
	});
</script>

<header class="head">
	<div>
		<h1>Märken <span class="muted">– {body.name}</span></h1>
		{#if map}<p class="muted">{map.name} · {map.description}</p>{/if}
	</div>
	{#if prog}
		<div class="term">
			<button class="btn ghost" onclick={() => prog && (term = termKey(shiftTerm(prog.term, -1)))} aria-label="Föregående termin">‹</button>
			<strong>{prog.term}</strong>
			<button class="btn ghost" onclick={() => prog && (term = termKey(shiftTerm(prog.term, 1)))} aria-label="Nästa termin">›</button>
		</div>
	{/if}
</header>

{#if error}<p class="card error">{error}</p>{/if}

{#if !prog}
	<p class="muted">Laddar…</p>
{:else if !map}
	<p class="card muted">Avdelningens gren har ingen karta ännu. Kartor och märken läggs in av förbundet.</p>
{:else}
	{#if prog.pending.length > 0}
		<section class="card pending">
			<h2>Väntar på godkännande <span class="badge accent">{prog.pending.length}</span></h2>
			{#each pendingByStep as [stepId, items] (stepId)}
				<div class="pgroup">
					<div class="pstep">
						<strong>{steps[stepId]?.name}</strong>
						{#if prog.can_write && items.length > 1}
							<button class="btn small" disabled={busy} onclick={() => act(items.map((i) => i.person_id), stepId, 'approve')}>Godkänn alla {items.length}</button>
						{/if}
					</div>
					<ul>
						{#each items as p (p.person_id)}
							<li>
								<span>{p.name} <span class="muted small">{sourceLabels[p.source] ?? p.source}{p.meeting ? ` · ${p.meeting}` : ''}</span></span>
								{#if prog.can_write}
									<span class="row-actions">
										<button class="btn small primary" disabled={busy} onclick={() => act([p.person_id], stepId, 'approve')}>Godkänn</button>
										<button class="btn small ghost" disabled={busy} onclick={() => act([p.person_id], stepId, 'undo')}>Neka</button>
									</span>
								{/if}
							</li>
						{/each}
					</ul>
				</div>
			{/each}
		</section>
	{/if}

	<div class="grid">
		<section class="card">
			<ProgramMap {map} {states} {counts} {selected} onselect={(id) => ((selected = id), (chosen = []))} />
			<p class="muted small legend">Siffran visar hur många av avdelningens {total} scouter som har klarat steget. Välj ett steg för att pricka av.</p>
		</section>

		{#if step}
			{@const b = step.badge_id ? badges[step.badge_id] : undefined}
			<section class="card stepcard" aria-live="polite">
				<h2>{step.name}</h2>
				{#if step.description}<p>{step.description}</p>{/if}
				<p class="muted small">
					{#if b}<span class="badge" style="background: {b.color}; color: #fff">{b.name}</span>{/if}
					{completionLabels[step.completion]}
				</p>
				<ul class="scouts">
					{#each prog.scouts as s (s.id)}
						{@const isDone = s.done.includes(step.id)}
						{@const isPending = s.pending.includes(step.id)}
						<li>
							{#if isDone || !prog.can_write}
								<span class="name"><span class="tick" aria-hidden="true">{isDone ? '✔' : ''}</span>{s.first_name} {s.last_name}</span>
							{:else}
								<label>
									<input type="checkbox" value={s.id} bind:group={chosen} />
									{s.first_name} {s.last_name}
								</label>
							{/if}
							{#if isDone}
								<span class="badge green">Klart</span>
								{#if prog.can_write}<button class="btn ghost small" title="Ångra" aria-label="Ångra för {s.first_name}" disabled={busy} onclick={() => act([s.id], step.id, 'undo')}>✕</button>{/if}
							{:else if isPending}
								<span class="badge accent">Väntar</span>
							{/if}
						</li>
					{/each}
				</ul>
				{#if prog.can_write}
					<button class="btn primary" disabled={busy || chosen.length === 0} onclick={() => act(chosen, step.id, 'complete')}>
						Pricka av {chosen.length || ''} {chosen.length === 1 ? 'scout' : 'scouter'}
					</button>
				{/if}
			</section>
		{/if}
	</div>

	<section class="card">
		<h2>Scouternas märken</h2>
		<table>
			<thead>
				<tr>
					<th>Scout</th>
					{#each map.badges as b (b.id)}<th><span class="swatch" style="background: {b.color}"></span>{b.name}</th>{/each}
					<th>Steg klara</th>
				</tr>
			</thead>
			<tbody>
				{#each prog.scouts as s (s.id)}
					<tr>
						<td>{s.first_name} {s.last_name}</td>
						{#each map.badges as b (b.id)}
							{@const n = s.done.filter((d) => steps[d]?.badge_id === b.id).length}
							<td>{#if s.badges.includes(b.id)}<span class="badge green">★ Taget</span>{:else}<span class="muted">{n}/{b.required}</span>{/if}</td>
						{/each}
						<td>{s.done.length} av {map.steps.length}</td>
					</tr>
				{/each}
			</tbody>
		</table>
	</section>

	{#if prog.meetings}
		<section class="card">
			<h2>Terminens möten</h2>
			<p class="muted small">Koppla de steg som mötet genomför. När närvaron registreras prickas stegen av för de närvarande.</p>
			<ul class="meetings">
				{#each prog.meetings as m (m.meeting.id)}
					<li>
						<span class="date">{fmtShort(m.meeting.date)}</span>
						<span class="what">
							{m.meeting.name}
							<span class="chips">
								{#each m.step_ids as sid (sid)}
									{@const st = steps[sid]}
									{#if st}<span class="badge" style="border-color: {st.badge_id ? badges[st.badge_id]?.color : ''}">{st.name}</span>{/if}
								{/each}
							</span>
						</span>
						{#if prog.can_write && editing !== m.meeting.id}
							<button class="btn small ghost" onclick={() => ((editing = m.meeting.id), (editSteps = [...m.step_ids]))}>
								{m.step_ids.length ? 'Ändra' : 'Lägg till steg'}
							</button>
						{/if}
						{#if editing === m.meeting.id}
							<div class="edit">
								{#each map.steps as st (st.id)}
									<label class="check"><input type="checkbox" value={st.id} bind:group={editSteps} /> {st.name}</label>
								{/each}
								<div class="row-actions">
									<button class="btn primary small" disabled={busy} onclick={() => saveMeeting(m.meeting.id)}>Spara</button>
									<button class="btn ghost small" onclick={() => (editing = null)}>Avbryt</button>
								</div>
							</div>
						{/if}
					</li>
				{/each}
			</ul>
		</section>
	{/if}
{/if}

<style>
	h1 .muted {
		font-weight: 400;
	}
	.head {
		display: flex;
		justify-content: space-between;
		align-items: flex-start;
		gap: var(--space-3);
		flex-wrap: wrap;
	}
	.head p {
		max-width: 720px;
	}
	.term {
		display: flex;
		align-items: center;
		gap: var(--space-2);
	}
	.grid {
		display: grid;
		grid-template-columns: minmax(0, 3fr) minmax(260px, 2fr);
		gap: var(--space-4);
		align-items: start;
		margin-bottom: var(--space-4);
	}
	@media (max-width: 900px) {
		.grid {
			grid-template-columns: minmax(0, 1fr);
		}
	}
	section.card {
		margin-bottom: var(--space-4);
	}
	.grid section.card {
		margin-bottom: 0;
	}
	h2 {
		margin-top: 0;
	}
	.legend {
		margin: var(--space-2) 0 0;
	}
	.pending ul,
	.scouts,
	.meetings {
		list-style: none;
		padding: 0;
		margin: 0;
	}
	.pgroup + .pgroup {
		margin-top: var(--space-3);
	}
	.pstep {
		display: flex;
		align-items: center;
		gap: var(--space-2);
		margin-bottom: 4px;
	}
	.pending li,
	.scouts li {
		display: flex;
		align-items: center;
		justify-content: space-between;
		gap: var(--space-2);
		padding: 4px 0;
		border-bottom: 1px solid var(--border);
	}
	.scouts .name {
		display: flex;
		align-items: center;
		gap: 6px;
		flex: 1;
	}
	.tick {
		display: inline-block;
		width: 1.1em;
		color: var(--sn-green);
		text-align: center;
	}
	.scouts label {
		display: flex;
		align-items: center;
		gap: 6px;
		flex: 1;
	}
	.stepcard .btn.primary {
		margin-top: var(--space-3);
	}
	.row-actions {
		display: flex;
		gap: 4px;
		flex-wrap: wrap;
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
		white-space: nowrap;
	}
	td {
		padding: 6px 8px;
		border-bottom: 1px solid var(--border);
	}
	.swatch {
		display: inline-block;
		width: 10px;
		height: 10px;
		border-radius: 50%;
		margin-right: 6px;
	}
	.meetings li {
		display: grid;
		grid-template-columns: 5em 1fr auto;
		gap: var(--space-2);
		align-items: baseline;
		padding: 6px 0;
		border-bottom: 1px solid var(--border);
	}
	.date {
		color: var(--muted);
		font-variant-numeric: tabular-nums;
	}
	.chips {
		display: inline-flex;
		flex-wrap: wrap;
		gap: 4px;
		margin-left: 6px;
	}
	.chips .badge {
		border: 2px solid transparent;
	}
	.edit {
		grid-column: 1 / -1;
		display: grid;
		grid-template-columns: repeat(auto-fill, minmax(200px, 1fr));
		gap: 4px var(--space-3);
		padding: var(--space-2) 0;
	}
	.edit .row-actions {
		grid-column: 1 / -1;
	}
	.check {
		display: flex;
		align-items: center;
		gap: 6px;
		font-size: 0.9rem;
	}
	.small {
		font-size: 0.82rem;
	}
	.error {
		color: var(--sn-red);
	}
</style>
