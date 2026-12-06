<script lang="ts">
	import { api, ApiError, feeStatusLabels, fmtDate, fmtSek, policeCheckLabels, type PersonDetail } from '#lib/api/client.ts';
	import { bodyHref } from '#lib/bodies.ts';
	import AuditList from '#lib/components/AuditList.svelte';
	import PersonPanel from '#lib/components/PersonPanel.svelte';
	import { personTab } from '#lib/modules/index.ts';
	import { session } from '#lib/session.svelte.ts';

	let person = $state<PersonDetail | null>(null);
	let missing = $state(false);
	let open = $state(false);

	$effect(() => {
		const me = session.me;
		if (!me) return;
		api.person(me.person_id)
			.then((p) => (person = p))
			.catch((e) => {
				if (e instanceof ApiError && e.status === 404) missing = true;
			});
	});
	const address = $derived(person?.addresses?.find((a) => a.is_primary) ?? person?.addresses?.[0]);
	const currentFee = $derived(person?.fees?.[0]);
</script>

<h1>Min profil</h1>

{#if session.me}
	<div class="grid">
		<section class="card">
			<h2>{session.me.name}</h2>
			<p class="muted">Medlemsnummer <span class="mono">{session.me.member_no}</span></p>
			{#if person}
				<dl>
					<dt>E-post</dt>
					<dd>{person.contact?.email ?? '–'}</dd>
					<dt>Mobil</dt>
					<dd>{person.contact?.mobile_phone ?? '–'}</dd>
					{#if address}
						<dt>Adress</dt>
						<dd>{address.line1}<br />{address.postcode} {address.city}</dd>
					{/if}
					<dt>Född</dt>
					<dd>{fmtDate(person.birth_date)}</dd>
					<dt>Kår</dt>
					<dd>{person.membership.group.name}</dd>
					{#if person.troop}<dt>Avdelning</dt><dd>{person.troop.name}</dd>{/if}
					{#if person.patrol}<dt>Patrull</dt><dd>{person.patrol.name}</dd>{/if}
					{#if currentFee}
						{@const s = feeStatusLabels[currentFee.status]}
						<dt>Avgift {currentFee.term}</dt>
						<dd>{fmtSek(currentFee.amount_ore)} <span class="badge {s.tone}">{s.label}</span></dd>
					{/if}
					{#if person.police_check?.required}
						{@const pc = policeCheckLabels[person.police_check.status]}
						<dt>Registerutdrag</dt>
						<dd><span class="badge {pc.tone}">{pc.label}</span>{#if person.police_check.valid_until} <span class="muted">till {fmtDate(person.police_check.valid_until)}</span>{/if}</dd>
					{/if}
				</dl>
				<button class="btn" onclick={() => (open = true)}>Visa alla mina uppgifter</button>
			{:else if missing}
				<p class="muted">Du är registrerad som vårdnadshavare. Vyn "Mina scouter", med anmälan av förhinder och fakturor, ingår inte i prototypen ännu.</p>
			{/if}
		</section>

		<section class="card">
			<h2>Roller</h2>
			{#if session.me.roles.length === 0}
				<p class="muted">Du har inga funktionärsroller.</p>
			{:else}
				<ul>
					{#each session.me.roles as r (r.body_id + r.role_key)}
						<li>{r.role_label} – <a href={bodyHref({ kind: r.body_kind, number: r.body_number })}>{r.body_name}</a></li>
					{/each}
				</ul>
			{/if}
			<h2>Integritet</h2>
			<h3 class="sub">Vem har sett mina uppgifter</h3>
			<AuditList personId={session.me.person_id} self />
			<p class="muted small">Kommer senare: ladda ner alla dina uppgifter (registerutdrag enligt GDPR) och hantera samtycken.</p>
		</section>

		<!-- Flikar från modulerna, t.ex. Närvaro (web/src/lib/modules/<modul>/PersonTab.svelte). -->
		{#each person?.module_tabs ?? [] as t (t.module + t.key)}
			{@const load = personTab(t.module)}
			{#if load}
				<section class="card wide">
					{#await load() then mod}
						<mod.default personId={session.me.person_id} tab={t.key} />
					{/await}
				</section>
			{/if}
		{/each}
	</div>
	{#if open && person}
		<PersonPanel id={person.id} onclose={() => (open = false)} />
	{/if}
{/if}

<style>
	.grid {
		display: grid;
		grid-template-columns: repeat(auto-fit, minmax(320px, 1fr));
		gap: var(--space-4);
	}
	dl {
		display: grid;
		grid-template-columns: 140px 1fr;
		gap: 6px var(--space-3);
	}
	dt {
		color: var(--muted);
	}
	dd {
		margin: 0;
	}
	/* Modulernas kort (t.ex. kartan i Märken) tar hela bredden. */
	.wide {
		grid-column: 1 / -1;
	}
	.sub {
		font-size: 1rem;
		margin: var(--space-2) 0;
	}
	.small {
		font-size: 0.82rem;
	}
</style>
