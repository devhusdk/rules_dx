import { redirect } from "@sveltejs/kit";
import { dev } from "$app/environment";
import { greet } from "$lib/greet";
import type { PageServerLoad } from "./$types";

export const load: PageServerLoad = ({ url }) => {
	if (dev) {
		redirect(307, "/");
	}
	return { greeting: greet(url.pathname) };
};
