// Modulernas komponenter i webbappen hittas automatiskt (docs/06-moduler.md, avsnitt 4.2):
//
//   web/src/lib/modules/<modul>/PersonTab.svelte  flik i personkortet och på Min profil
//                                                 (props: personId, tab = flikens nyckel i manifestet)
//   web/src/lib/modules/<modul>/BodyCard.svelte   kort på enhetens översikt (props: body)
//
// Servern bestämmer vilka flikar som visas (modulen är på och den inloggade har behörighet).
// Kärnans sidor känner inte till modulerna; en ny modul lägger bara till filer här.
import type { Component } from 'svelte';
import type { Body } from '#lib/api/client.ts';

type PersonTabProps = { personId: string; tab: string };
type BodyCardProps = { body: Body };
type Loader<P extends Record<string, unknown>> = () => Promise<{ default: Component<P> }>;

const tabLoaders = import.meta.glob<{ default: Component<PersonTabProps> }>('./*/PersonTab.svelte');
const cardLoaders = import.meta.glob<{ default: Component<BodyCardProps> }>('./*/BodyCard.svelte');

/** Komponenten för en moduls flik i personkortet, om modulen har en. Laddas först när fliken öppnas. */
export function personTab(module: string): Loader<PersonTabProps> | undefined {
	const path = `./${module}/PersonTab.svelte`;
	return path in tabLoaders ? tabLoaders[path] : undefined;
}

/** Översiktskort för de moduler som är på för enheten. */
export function bodyCards(active: string[]): { module: string; load: Loader<BodyCardProps> }[] {
	return active.flatMap((module) => {
		const path = `./${module}/BodyCard.svelte`;
		return path in cardLoaders ? [{ module, load: cardLoaders[path] }] : [];
	});
}
