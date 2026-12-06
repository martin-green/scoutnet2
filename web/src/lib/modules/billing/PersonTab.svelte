<script lang="ts">
	// Fliken Fakturor i personkortet och på Min profil.
	import { ApiError, fmtDate } from '#lib/api/client.ts';
	import { Term } from './term.ts';
	import { channelLabels, invoiceStatus, kr, pdfUrl, personInvoices, type InvoiceRow } from './api.ts';

	let { personId }: { personId: string; tab: string } = $props();
	let rows = $state<InvoiceRow[] | null>(null);
	let error = $state<string | null>(null);

	$effect(() => {
		const id = personId;
		let current = true;
		personInvoices(id)
			.then((r) => current && (rows = r))
			.catch((e) => current && (error = e instanceof ApiError && e.status === 403 ? 'Du får inte se fakturorna.' : String(e)));
		return () => (current = false);
	});
</script>

<section>
	<h3>Fakturor</h3>
	{#if error}
		<p class="muted">{error}</p>
	{:else if !rows}
		<p class="muted">Laddar…</p>
	{:else if rows.length === 0}
		<p class="muted">Inga fakturor från Scoutnet 2 ännu.</p>
	{:else}
		<ul class="invoices">
			{#each rows as i (i.id)}
				{@const st = invoiceStatus[i.status]}
				<li>
					<div class="top">
						<strong>{Term(i.term_id)} · {kr(i.amount_ore)}</strong>
						<span class="badge {st?.tone}">{st?.label ?? i.status}</span>
					</div>
					<div class="muted small">
						Till {i.payer_name} via {channelLabels[i.channel] ?? i.channel} · förfaller {fmtDate(i.due_date)} · OCR <span class="mono">{i.ocr}</span>
						{#if i.returned_at}<span class="badge red">Returpost</span>{/if}
					</div>
					{#if i.payments.length}<div class="small">Betalt: {i.payments.join('; ')}</div>{/if}
					<a class="small" href={pdfUrl(i.id)} target="_blank" rel="noopener">Visa fakturan (PDF)</a>
				</li>
			{/each}
		</ul>
	{/if}
</section>

<style>
	h3 {
		margin-top: 0;
	}
	.invoices {
		list-style: none;
		padding: 0;
		margin: 0;
	}
	.invoices li {
		padding: 8px 0;
		border-bottom: 1px solid var(--border);
		display: grid;
		gap: 2px;
	}
	.top {
		display: flex;
		justify-content: space-between;
		gap: var(--space-2);
	}
	.small {
		font-size: 0.82rem;
	}
</style>
