import { defineParams } from "@sveltejs/kit/params";

export const params = defineParams({
	count: (param) => (/^\d+$/.test(param) ? Number(param) : undefined),
});
