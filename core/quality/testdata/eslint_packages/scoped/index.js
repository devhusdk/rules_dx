const short = {
	create: (context) => ({
		"Identifier[name=/^.$/]": (node) => {
			context.report({ message: `${node.name} is too short`, node });
		},
	}),
};

export default { rules: { short } };
