<script lang="ts">
	// Fliken Märken i personkortet och på Min profil: scoutens karta med pjäsen, märken och nästa steg.
	import { ApiError, fmtDate } from '#lib/api/client.ts';
	import ProgramMap, { type StepState } from './ProgramMap.svelte';
	import { completionLabels, personProgram, reportStep, sourceLabels, withdrawReport, type PersonProgram } from './api.ts';

	let { personId }: { personId: string; tab: string } = $props();

	let data = $state<PersonProgram | null>(null);
	let error = $state<string | null>(null);
	let selected = $state<string | null>(null);
	let busy = $state(false);

	$effect(() => {
		const id = personId;
		let current = true;
		personProgram(id)
			.then((d) => {
				if (!current) return;
				data = d;
				selected = d.open_steps[0] ?? d.piece ?? null;
			})
			.catch((e) => current && (error = e instanceof ApiError && e.status === 403 ? 'Du får inte se märkena.' : String(e)));
		return () => (current = false);
	});

	const states = $derived.by(() => {
		const out: Record<string, StepState> = {};
		if (!data?.map) return out;
		for (const s of data.map.steps) out[s.id] = 'locked';
		for (const id of data.open_steps) out[id] = 'open';
		for (const p of data.progress) out[p.step_id] = p.status === 'done' ? 'done' : 'pending';
		return out;
	});
	const step = $derived(data?.map?.steps.find((s) => s.id === selected));
	const progress = $derived(data?.progress.find((p) => p.step_id === selected));
	const badgeOf = (id?: string | null) => data?.map?.badges.find((b) => b.id === id);

	async function run(action: () => Promise<PersonProgram>) {
		busy = true;
		error = null;
		try {
			data = await action();
		} catch (e) {
			error = e instanceof ApiError ? (e.problem?.detail ?? e.message) : String(e);
		} finally {
			busy = false;
		}
	}
</script>

<section>
	{#if error}
		<p class="muted">{error}</p>
	{:else if !data}
		<p class="muted">Laddar…</p>
	{:else if !data.map}
		<h3>Märken</h3>
		<p class="muted">Det finns ingen karta för personens avdelning.</p>
	{:else}
		<h3>{data.map.name}</h3>
		<ProgramMap map={data.map} {states} piece={data.piece} {selected} onselect={(id) => (selected = id)} />

		<ul class="badges">
			{#each data.badges as bs (bs.badge_id)}
				{@const b = badgeOf(bs.badge_id)}
				{#if b}
					<li class:earned={bs.earned} style="--badge: {b.color}">
						<span class="emblem" aria-hidden="true">{bs.earned ? '★' : ''}</span>
						<span class="what">
							<strong>{b.name}</strong>
							<span class="muted small">{bs.earned ? 'Taget!' : `${bs.done} av ${bs.required} steg`}</span>
							<span class="bar" aria-hidden="true"><span style="width: {Math.min(100, (bs.done / bs.required) * 100)}%"></span></span>
						</span>
					</li>
				{/if}
			{/each}
		</ul>

		{#if step}
			{@const b = badgeOf(step.badge_id)}
			<div class="step" aria-live="polite">
				<h4>{step.name}</h4>
				{#if step.description}<p>{step.description}</p>{/if}
				<p class="muted small">
					{#if b}<span class="badge" style="background: {b.color}; color: #fff">{b.name}</span>{/if}
					{completionLabels[step.completion]}
				</p>
				{#if progress}
					<p>
						{#if progress.status === 'done'}✔ Klart {fmtDate(progress.recorded_at)}{:else}⏳ Väntar på att en ledare godkänner{/if}
						<span class="muted small">({sourceLabels[progress.source] ?? progress.source})</span>
					</p>
					{#if data.can_report && progress.status === 'pending' && progress.source === 'scout'}
						<button class="btn" disabled={busy} onclick={() => run(() => withdrawReport(personId, step.id))}>Ta tillbaka</button>
					{/if}
				{:else if data.can_report}
					<button class="btn primary" disabled={busy} onclick={() => run(() => reportStep(personId, step.id))}>
						Jag har gjort det här
					</button>
					<p class="muted small">Din ledare får se det och godkänner.</p>
				{/if}
			</div>
		{/if}
	{/if}
</section>

<style>
	h3 {
		margin-top: 0;
	}
	.badges {
		list-style: none;
		padding: 0;
		margin: var(--space-3) 0;
		display: grid;
		grid-template-columns: repeat(auto-fill, minmax(150px, 1fr));
		gap: var(--space-2);
	}
	.badges li {
		display: flex;
		gap: var(--space-2);
		align-items: center;
	}
	.emblem {
		flex: none;
		display: grid;
		place-items: center;
		width: 36px;
		height: 36px;
		border-radius: 50%;
		border: 3px solid var(--badge);
		color: #fff;
		font-size: 1.1rem;
	}
	.earned .emblem {
		background: var(--badge);
	}
	.what {
		display: flex;
		flex-direction: column;
		min-width: 0;
		flex: 1;
	}
	.bar {
		display: block;
		height: 5px;
		border-radius: 3px;
		background: var(--border);
		margin-top: 3px;
	}
	.bar span {
		display: block;
		height: 100%;
		border-radius: 3px;
		background: var(--badge);
	}
	.step {
		border-top: 1px solid var(--border);
		padding-top: var(--space-2);
	}
	.step h4 {
		margin: 0 0 4px;
	}
	.step p {
		margin: 4px 0;
	}
	.small {
		font-size: 0.82rem;
	}
</style>
