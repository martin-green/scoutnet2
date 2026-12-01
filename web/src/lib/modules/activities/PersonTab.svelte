<script lang="ts">
	// Fliken Arrangemang. För den inloggade: listan med Mina, För dig och Alla (planen 9.6). För
	// någon annan (en ledare som tittar i personkortet): personens anmälningar.
	import { ApiError } from '#lib/api/client.ts';
	import { session } from '#lib/session.svelte.ts';
	import ActivityView from './ActivityView.svelte';
	import { activities, activity, kindLabels, kr, personActivities, statusLabels, when, type ActivityDetail, type ActivityRow, type MyActivity } from './api.ts';

	let { personId }: { personId: string; tab: string } = $props();
	const isSelf = $derived(session.me?.person_id === personId);

	type Tab = 'mine' | 'for_you' | 'all';
	let tab = $state<Tab>('for_you');
	let rows = $state<ActivityRow[] | null>(null);
	let theirs = $state<MyActivity[] | null>(null);
	let q = $state('');
	let open = $state<ActivityDetail | null>(null);
	let error = $state<string | null>(null);
	let chosenOnce = false;

	async function load() {
		error = null;
		try {
			if (!isSelf) {
				theirs = await personActivities(personId);
				return;
			}
			rows = await activities(tab, q);
			// Mina visas först om man har något (planen 9.6).
			if (!chosenOnce) {
				chosenOnce = true;
				const mine = await activities('mine');
				if (mine.some((r) => !r.is_past)) {
					tab = 'mine';
					rows = mine;
				}
			}
		} catch (e) {
			error = e instanceof ApiError && e.status === 403 ? 'Du får inte se arrangemangen.' : String(e);
		}
	}
	$effect(() => {
		void personId;
		void tab;
		load();
	});

	async function show(id: string) {
		open = await activity(id);
	}
	function status(r: ActivityRow): { label: string; tone: string } | null {
		const m = r.mine.find((x) => x.status !== 'cancelled');
		if (m) return { label: `${statusLabels[m.status].label}${r.mine.length > 1 || m.person_id !== personId ? `: ${m.name.split(' ')[0]}` : ''}`, tone: statusLabels[m.status].tone };
		if (r.is_open && r.places_left === 0) return { label: 'Fullt, väntelista', tone: 'accent' };
		if (r.closes_in_days != null && r.closes_in_days <= 7) return { label: `Anmälan stänger om ${r.closes_in_days} dagar`, tone: 'accent' };
		return null;
	}
</script>

<section>
	<h3>Arrangemang</h3>
	{#if error}<p class="muted">{error}</p>{/if}
	{#if !isSelf}
		{#if theirs && theirs.length === 0}
			<p class="muted">Inte anmäld till något.</p>
		{:else if theirs}
			<ul class="rows">
				{#each theirs as a (a.id)}
					<li><span><strong>{a.name}</strong><br /><span class="muted small">{new Date(a.starts_at).toLocaleDateString('sv-SE')} · {a.organizer}</span></span><span class="badge {statusLabels[a.status]?.tone}">{statusLabels[a.status]?.label}</span></li>
				{/each}
			</ul>
		{/if}
	{:else if open}
		<ActivityView bind:detail={open} onclose={() => ((open = null), load())} />
	{:else}
		<nav class="tabs" aria-label="Arrangemang">
			{#each [['mine', 'Mina'], ['for_you', 'För dig'], ['all', 'Alla']] as [k, label] (k)}
				<button class="tab" class:on={tab === k} aria-current={tab === k ? 'page' : undefined} onclick={() => (tab = k as Tab)}>{label}</button>
			{/each}
		</nav>
		{#if tab === 'all'}
			<input class="input search" type="search" placeholder="Sök namn, plats eller arrangör" bind:value={q} onkeydown={(e) => e.key === 'Enter' && load()} aria-label="Sök" />
		{/if}
		{#if rows && rows.length === 0}
			<p class="muted">{tab === 'mine' ? 'Du är inte anmäld till något.' : 'Inga arrangemang just nu.'}</p>
		{:else if rows}
			<ul class="rows">
				{#each rows as r (r.id)}
					{@const st = status(r)}
					<li class:past={r.is_past}>
						<button class="link" onclick={() => show(r.id)}>
							<strong>{r.name}</strong>
							<span class="muted small">{kindLabels[r.kind]} · {when(r.starts_at, r.ends_at)} · {r.organizer.context} · {kr(r.fee_ore)}</span>
						</button>
						{#if st}<span class="badge {st.tone}">{st.label}</span>{/if}
					</li>
				{/each}
			</ul>
		{/if}
	{/if}
</section>

<style>
	h3 {
		margin-top: 0;
	}
	.tabs {
		display: flex;
		border-bottom: 1px solid var(--border);
		margin-bottom: var(--space-2);
	}
	.tab {
		all: unset;
		cursor: pointer;
		padding: 6px 12px;
		border-bottom: 3px solid transparent;
		font-weight: 600;
		color: var(--muted);
	}
	.tab.on {
		color: var(--text);
		border-bottom-color: var(--primary);
	}
	.tab:focus-visible {
		outline: 2px solid var(--primary);
	}
	.search {
		width: 100%;
		box-sizing: border-box;
		margin-bottom: var(--space-2);
	}
	.rows {
		list-style: none;
		padding: 0;
		margin: 0;
	}
	.rows li {
		display: flex;
		justify-content: space-between;
		align-items: center;
		gap: var(--space-2);
		border-bottom: 1px solid var(--border);
		padding: 6px 0;
	}
	.rows li.past {
		opacity: 0.6;
	}
	.link {
		all: unset;
		cursor: pointer;
		display: flex;
		flex-direction: column;
		gap: 2px;
		flex: 1;
		min-width: 0;
	}
	.link:hover strong,
	.link:focus-visible strong {
		color: var(--primary);
		text-decoration: underline;
	}
	.small {
		font-size: 0.82rem;
	}
</style>
