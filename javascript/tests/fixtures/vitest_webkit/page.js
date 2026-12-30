export function show(text) {
	document.body.innerHTML = `<p>${text}</p>`;
	return document.querySelector("p").offsetHeight;
}
