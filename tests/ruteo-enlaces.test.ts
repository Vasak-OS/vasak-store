/**
 * Guardia del ruteo de deep-links `vsk-store://` a la instancia viva (#61).
 *
 * El pegamento de entorno (el callback de instancia única, el comando que
 * entrega el enlace) no se puede correr sin escritorio, y romperlo no falla al
 * compilar: el argumento se descarta en silencio y reabrir la tienda por un
 * enlace sólo la enfoca. Estas pruebas leen las fuentes y fallan si se corta
 * alguno de los hilos del ruteo.
 */

import { describe, expect, test } from 'bun:test';

const leer = (ruta: string) => Bun.file(new URL(ruta, import.meta.url)).text();

const lib = await leer('../src-tauri/src/lib.rs');
const instancia = await leer('../src-tauri/src/instancia_unica.rs');
const comandos = await leer('../src-tauri/src/comandos.rs');

describe('el argumento del enlace no se descarta', () => {
	test('el callback de instancia única le pasa argv a reabrir', () => {
		expect(lib).toMatch(
			/single_instance::init\(\|app, argv, _cwd\|\s*\{\s*instancia_unica::reabrir\(app, argv\)/
		);
	});

	test('el estado del enlace pendiente está registrado', () => {
		expect(lib).toContain('.manage(vasak_store_deeplink::EnlacePendiente::default())');
	});

	test('reabrir guarda la acción y además la emite', () => {
		const cuerpo = instancia.slice(instancia.indexOf('pub fn reabrir'));
		expect(cuerpo).toContain('de_argumentos(');
		// Guardar va ANTES de emitir: si el evento sale primero y el frontend aún
		// no escucha, lo pendiente tiene que estar ya guardado para recogerlo.
		const guardar = cuerpo.indexOf('.guardar(');
		const emitir = cuerpo.indexOf('emit(EVENTO_NAVEGAR');
		expect(guardar).toBeGreaterThan(-1);
		expect(emitir).toBeGreaterThan(-1);
		expect(guardar).toBeLessThan(emitir);
	});

	test('el evento que emite es el que escucha el frontend', async () => {
		expect(instancia).toContain('const EVENTO_NAVEGAR: &str = "navegar-a";');
		const app = await leer('../src/App.vue');
		expect(app).toContain("listen<AccionNavegacion>('navegar-a'");
	});

	test('enlace_de_apertura prefiere lo pendiente y cae a los argumentos', () => {
		const cuerpo = comandos.slice(comandos.indexOf('pub fn enlace_de_apertura'));
		const tomar = cuerpo.indexOf('.tomar()');
		const args = cuerpo.indexOf('de_argumentos(std::env::args()');
		expect(tomar).toBeGreaterThan(0);
		expect(args).toBeGreaterThan(tomar);
		expect(cuerpo).toContain('.or_else(');
	});
});
