<script lang="ts">
	// Modul Statsbidrag. Kåren: årshjul, jämförelse mellan nivåerna, kontroll per medlemsförening och
	// ansökan. Avdelning och patrull: årsmötet.
	import { ApiError, fmtDateTime } from '#lib/api/client.ts';
	import { bodyHref } from '#lib/bodies.ts';
	import AnnualMeetingGuide from '#lib/modules/state_grant/AnnualMeetingGuide.svelte';
	import { chooseLevel, kr, levelLabels, meetingLabels, snapshot, stateGrant, submit, type StateGrant } from '#lib/modules/state_grant/api.ts';
	import type { PageProps } from './$types';

	let { data }: PageProps = $props();
	const body = $derived(data.body);
	const key = $derived(`${body.kind}-${body.number}`);
	const isGroup = $derived(body.kind === 'group');

	let year = $state(new Date().getFullYear());
	let sg = $state<StateGrant | null>(null);
	let error = $state<string | null>(null);
	let busy = $state(false);
	let guide = $state<{ key: string; name: string } | null>(null);

	const message = (e: unknown) =>
		e instanceof ApiError && e.problem?.code === 'step_up_required'
			? 'Kräver färsk inloggning med ScoutID.'
			: e instanceof ApiError
				? (e.problem?.detail ?? e.message)
				: String(e);

	$effect(() => {
		if (!isGroup) return;
		const k = key;
		const y = year;
		stateGrant(k, y)
			.then((s) => (sg = s))
			.catch((e) => (error = message(e)));
	});

	async function act(f: () => Promise<StateGrant>) {
		busy = true;
		error = null;
		try {
			sg = await f();
		} catch (e) {
			error = message(e);
		} finally {
			busy = false;
		}
	}

	const chosen = $derived(sg?.levels.find((l) => l.level === sg?.level));
	// Var i årshjulet kåren är: förbereda, ögonblicksbild, årsmöten och ansökan, kansliets granskning.
	const now = $derived(sg?.application ? 3 : sg?.snapshot_taken_at ? 2 : 0);
	const kindOf: Record<string, string> = { group: 'group', troop: 'troop', patrol: 'patrol' };
</script>

<header class="head">
	<h1>Statsbidrag <span class="muted">– {body.name}</span></h1>
	<div class="term">
		<button class="btn ghost" onclick={() => year--} aria-label="Föregående år">‹</button>
		<strong>{year}</strong>
		<button class="btn ghost" onclick={() => year++} aria-label="Nästa år">›</button>
	</div>
</header>

{#if error}<p class="card error" role="alert">{error}</p>{/if}

{#if !isGroup}
	<section class="card">
		<AnnualMeetingGuide bodyKey={key} {year} />
	</section>
{:else if sg}
	<ol class="wheel" aria-label="Årshjulet">
		{#each ['Förbered: välj nivå och kontrollera', `Ögonblicksbild 31 december ${sg.year}`, 'Årsmöten och ansökan', 'Kansliet granskar'] as label, i (i)}
			<li class:done={i < now} class:now={i === now}>{label}{#if i === now} <span class="badge blue">Du är här</span>{/if}</li>
		{/each}
	</ol>

	<section class="levels">
		{#each sg.levels as l (l.level)}
			<article class="card level" class:selected={l.level === sg.level}>
				<h2>{l.label}</h2>
				<p class="big">{kr(l.estimate_ore)}</p>
				<p class="muted">{l.passing} av {l.associations.length} medlemsföreningar godkända · {l.counted_members} medlemmar 6–25 år</p>
				{#if l.level === sg.level}
					<span class="badge green">{sg.level_chosen ? 'Vald nivå' : 'Ger mest'}</span>
				{:else if sg.can_manage && !sg.application}
					<button class="btn small" disabled={busy} onclick={() => act(() => chooseLevel(key, year, l.level))}>Välj</button>
				{/if}
			</article>
		{/each}
	</section>
	<p class="muted small">Uppskattningen bygger på förra årets belopp ({kr(sg.rules.per_member_ore)} per medlem, {kr(sg.rules.per_association_ore)} per förening, påhittade i prototypen). Regler: {sg.rules.min_age}–{sg.rules.max_age} år, minst {sg.rules.min_members} medlemmar och {sg.rules.min_share_pct} % i åldern.</p>
	{#if sg.level_chosen === false && sg.can_manage && !sg.application}
		<p><button class="btn primary" disabled={busy} onclick={() => act(() => chooseLevel(key, year, sg!.level))}>Välj {levelLabels[sg.level].toLowerCase()}</button></p>
	{/if}

	{#if sg.suggestions.length}
		<section class="card">
			<h2>Förslag</h2>
			<ul>{#each sg.suggestions as s (s)}<li>{s}</li>{/each}</ul>
		</section>
	{/if}

	{#if chosen}
		<section class="card">
			<h2>Medlemsföreningar: {chosen.label.toLowerCase()}</h2>
			<table>
				<thead><tr><th>Förening</th><th class="num">Medlemmar</th><th class="num">6–25 år</th><th class="num">Bekräftade</th><th>Regler</th><th>Årsmöte</th></tr></thead>
				<tbody>
					{#each chosen.associations as a (a.body_id)}
						{@const ms = meetingLabels[a.meeting]}
						<tr>
							<td><strong>{a.name}</strong></td>
							<td class="num">{a.check.members}</td>
							<td class="num">{a.check.in_age} ({a.check.share_pct} %)</td>
							<td class="num">{a.check.confirmed}</td>
							<td>{#if a.check.ok}✅ {kr(a.check.estimate_ore)}{:else}⚠ {a.check.problems.join('. ')}{/if}</td>
							<td>
								<span class="badge {ms.tone}">{ms.label}</span>
								{#if a.check.ok}
									<button class="btn ghost small" onclick={() => (guide = { key: `${kindOf[a.kind]}-${a.number}`, name: a.name })}>
										{a.meeting === 'signed' ? 'Visa' : 'Håll årsmöte'}
									</button>
								{/if}
							</td>
						</tr>
					{/each}
				</tbody>
			</table>
		</section>
	{/if}

	{#if guide}
		<section class="card">
			<button class="btn ghost small close" onclick={() => (guide = null)} aria-label="Stäng">✕</button>
			<AnnualMeetingGuide bodyKey={guide.key} {year} />
		</section>
	{/if}

	<section class="card">
		<h2>Ögonblicksbild och ansökan</h2>
		{#if sg.snapshot_taken_at}
			<p>🔒 Ögonblicksbilden togs {fmtDateTime(sg.snapshot_taken_at)} och kan inte ändras. Kontrollen ovan bygger på den.</p>
		{:else}
			<p>Kontrollen bygger på läget just nu. Ögonblicksbilden tas av sig själv 31 december {sg.year}.</p>
			{#if sg.can_manage}<button class="btn" disabled={busy} onclick={() => confirm('Ta ögonblicksbilden nu? Den kan inte ändras efteråt.') && act(() => snapshot(key, year))}>Ta ögonblicksbilden nu (demo)</button>{/if}
		{/if}
		{#if sg.application}
			<p class="ok">✔ Ansökan är inskickad {fmtDateTime(sg.application.submitted_at)}: {sg.application.associations} medlemsföreningar på {levelLabels[sg.application.level].toLowerCase()}nivå, {sg.application.members} medlemmar, uppskattat {kr(sg.application.estimate_ore)}.</p>
		{:else if sg.missing.length}
			<p>Innan ansökan kan skickas:</p>
			<ul>{#each sg.missing as m (m)}<li>{m}</li>{/each}</ul>
		{:else if sg.can_manage}
			<button class="btn primary" disabled={busy} onclick={() => act(() => submit(key, year))}>Skicka in ansökan</button>
		{/if}
	</section>
	<p class="muted small"><a href={bodyHref(body)}>Tillbaka till {body.name}</a></p>
{:else}
	<p class="muted">Laddar…</p>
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
	.term {
		display: flex;
		align-items: center;
		gap: var(--space-2);
	}
	.wheel {
		display: grid;
		grid-template-columns: repeat(auto-fit, minmax(180px, 1fr));
		gap: var(--space-2);
		list-style: none;
		padding: 0;
		margin: 0 0 var(--space-4);
		counter-reset: step;
	}
	.wheel li {
		border: 1px solid var(--border);
		border-radius: var(--radius-control);
		padding: var(--space-2) var(--space-3);
		background: var(--surface);
		color: var(--muted);
	}
	.wheel li.done {
		color: var(--text);
		border-color: var(--sn-green);
	}
	.wheel li.now {
		color: var(--text);
		border-color: var(--primary);
		font-weight: 600;
	}
	.levels {
		display: grid;
		grid-template-columns: repeat(auto-fit, minmax(220px, 1fr));
		gap: var(--space-3);
	}
	.level h2 {
		margin: 0;
		font-size: 1.05rem;
	}
	.level.selected {
		border: 2px solid var(--sn-green);
	}
	.big {
		font-size: 1.6rem;
		font-weight: 700;
		margin: 4px 0;
	}
	section.card {
		margin-bottom: var(--space-4);
		position: relative;
	}
	.close {
		position: absolute;
		top: var(--space-2);
		right: var(--space-2);
	}
	h2 {
		margin-top: 0;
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
	.num {
		text-align: right;
		white-space: nowrap;
	}
	.ok {
		border-left: 4px solid var(--sn-green);
		padding-left: var(--space-2);
	}
	.error {
		color: var(--sn-red);
	}
	.small {
		font-size: 0.82rem;
	}
</style>
