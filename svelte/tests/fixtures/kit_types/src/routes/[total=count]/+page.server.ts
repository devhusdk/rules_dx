import type { PageServerLoad } from "./$types";

export const load: PageServerLoad = ({ params }) => ({
	next: params.total + 1,
	rounded: params.total.toFixed(0),
});
