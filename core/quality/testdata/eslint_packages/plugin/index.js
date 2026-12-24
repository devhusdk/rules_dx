import { banned } from "acme-words";

const words = {
	create: (context) => ({
		[`Identifier[name=/^(${banned.join("|")})$/]`]: (node) => {
			context.report({ message: `${node.name} is banned`, node });
		},
	}),
};

export default { rules: { words } };
