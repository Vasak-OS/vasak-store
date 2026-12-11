/**
 * La minor de cada paquete npm `@tauri-apps/*` casa con la de su crate.
 *
 * El CLI de Tauri corta `tauri build` cuando la minor de un paquete npm no es
 * la del crate de Rust que le corresponde. Nada del resto de la puerta lo
 * mira: `bun install` y `cargo` resuelven cada uno por su lado, y el desalineado
 * aparece recién al compilar.
 *
 * Pasó: `@tauri-apps/api` resolvía 2.13.x y el crate `tauri` no pasaba de
 * 2.12.x; `@tauri-apps/plugin-shell` resolvía 2.6.0 con el crate en 2.4.0.
 *
 * Se lee lo resuelto (`bun.lock` y `Cargo.lock`), no lo declarado: un rango
 * como `^2.4.1` no dice qué se instaló.
 */

import { describe, expect, test } from 'bun:test';

const RAIZ = new URL('..', import.meta.url);

const manifiesto = JSON.parse(await Bun.file(new URL('package.json', RAIZ)).text());
const bunLock = await Bun.file(new URL('bun.lock', RAIZ)).text();
const cargoLock = await Bun.file(new URL('Cargo.lock', RAIZ)).text();

/** `2.12.5` pasa a `2.12`. */
const minor = (version: string) => version.split('.').slice(0, 2).join('.');

/** Versión npm resuelta de la dependencia de nivel superior (no las copias anidadas bajo otros paquetes). */
function versionNpmResuelta(paquete: string): string | undefined {
	const escapado = paquete.replace(/[.*+?^${}()|[\]\\]/g, '\\$&');
	const coincidencia = new RegExp(`^\\s{4}"${escapado}": \\["${escapado}@([^"]+)"`, 'm').exec(
		bunLock
	);
	return coincidencia?.[1];
}

/** Versión del crate en `Cargo.lock`. */
function versionDelCrate(crate: string): string | undefined {
	const coincidencia = new RegExp(`^name = "${crate}"\\nversion = "([^"]+)"`, 'm').exec(cargoLock);
	return coincidencia?.[1];
}

/** `@tauri-apps/api` es el crate `tauri`; `@tauri-apps/plugin-x`, `tauri-plugin-x`. */
function crateDe(paquete: string): string | undefined {
	if (paquete === '@tauri-apps/api') return 'tauri';
	const plugin = /^@tauri-apps\/plugin-(.+)$/.exec(paquete);
	return plugin ? `tauri-plugin-${plugin[1]}` : undefined;
}

const declarados = Object.keys({
	...manifiesto.dependencies,
	...manifiesto.devDependencies,
}).filter((paquete) => crateDe(paquete) !== undefined);

describe('los paquetes npm de Tauri y sus crates', () => {
	test('el proyecto declara al menos la api y el plugin de shell', () => {
		// Si esto falla, el mapeo dejó de mirar lo que importa y las pruebas de abajo pasarían vacías.
		expect(declarados).toContain('@tauri-apps/api');
		expect(declarados).toContain('@tauri-apps/plugin-shell');
	});

	for (const paquete of declarados) {
		const crate = crateDe(paquete) as string;
		test(`${paquete} y el crate ${crate} están en la misma minor: si no, \`tauri build\` se corta`, () => {
			const npm = versionNpmResuelta(paquete);
			const rust = versionDelCrate(crate);
			expect(npm, `${paquete} no figura resuelto en bun.lock`).toBeDefined();
			expect(rust, `el crate ${crate} no figura en Cargo.lock`).toBeDefined();
			expect(
				minor(npm as string),
				`${paquete}@${npm} (bun.lock) no casa con ${crate} ${rust} (Cargo.lock)`
			).toBe(minor(rust as string));
		});
	}
});
