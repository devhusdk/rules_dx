import { redirect } from "@sveltejs/kit";
import { dev } from "$app/environment";
import { greet } from "$lib/greet";
import type { PageServerLoad } from "./$types";

const temporaryRedirect = 307;

export const load: PageServerLoad = ({ url }) => {
	if (dev) {
		redirect(temporaryRedirect, "/");
	}
	return { greeting: greet(url.pathname) };
};
