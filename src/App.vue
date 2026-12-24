<script setup lang="ts">
import { invoke } from '@tauri-apps/api/core';
import { listen, type UnlistenFn } from '@tauri-apps/api/event';
import { useConfigStore } from '@vasakgroup/plugin-config-manager';
import { onMounted, onUnmounted, type Ref, ref } from 'vue';
import { useRouter } from 'vue-router';
import OperationPanel from '@/components/store/OperationPanel.vue';
import WindowAppLayout from '@/layouts/WindowAppLayout.vue';
import { useOperaciones } from '@/stores/operaciones';
import { useTienda } from '@/stores/tienda';
import { type AccionNavegacion, enlaceDeApertura } from '@/tools/api';
import { destinoDe } from '@/tools/navegacion';
import { saveTheme } from '@/tools/theme-cache';

const unListenConfig: Ref<UnlistenFn | null> = ref(null);
const unListenNavegar: Ref<UnlistenFn | null> = ref(null);
const router = useRouter();
const operaciones = useOperaciones();
const tienda = useTienda();

onMounted(async () => {
	// Afina el WebKit de la ventana para bajar su consumo de memoria. Sin
	// bloquear: si falla, la ventana abre igual.
	invoke('tune_webview').catch(() => {});

	// Los eventos del backend se escuchan desde acá, una sola vez: una
	// instalación empezada en una sección se sigue mirando desde otra, y si la
	// suscripción viviera en la pantalla se perderían los eventos del medio.
	await operaciones.escuchar();
	await tienda.contar();

	// Los dos `try` son separados a propósito. Con uno solo, un fallo al
	// suscribirse dejaba la configuración sin cargar aunque la carga hubiera
	// salido bien, y la ventana abría con los colores y las fuentes de reserva.
	const configStore = useConfigStore();
	try {
		await configStore.loadConfig().then(() => saveTheme());
	} catch (error: unknown) {
		console.error('Error al cargar configuración en App.vue', error);
	}

	try {
		unListenConfig.value = await listen('config-changed', async () => {
			document.startViewTransition(() => {
				configStore.loadConfig().then(() => saveTheme());
			});
		});
	} catch (error: unknown) {
		console.error('No se pudo escuchar los cambios de configuración', error);
	}

	// Una segunda invocación (abrir un `vsk-store://` con la tienda ya abierta)
	// llega por acá en vez de levantar otra ventana.
	// Si el evento llega antes que la respuesta de `enlaceDeApertura()`, esa
	// respuesta puede traer el enlace VIEJO de argv: Tauri no ordena el despacho
	// de un evento contra el resultado de un invoke. El flag evita que el
	// arranque en frío pise una navegación más nueva ya hecha por el evento.
	let yaNavegoPorEnlace = false;
	try {
		unListenNavegar.value = await listen<AccionNavegacion>('navegar-a', (e) => {
			yaNavegoPorEnlace = true;
			router.push(destinoDe(e.payload)).catch((error: unknown) => {
				console.error('No se pudo navegar al enlace recibido', error);
			});
		});
	} catch (error: unknown) {
		console.error('No se pudo escuchar la navegación por enlace', error);
	}

	// El deep-link con el que se abrió la app (arranque en frío).
	try {
		const accion = await enlaceDeApertura();
		if (accion && !yaNavegoPorEnlace) await router.push(destinoDe(accion));
	} catch (error: unknown) {
		console.error('No se pudo abrir el enlace de apertura', error);
	}
});

onUnmounted(() => {
	unListenConfig.value?.();
	unListenNavegar.value?.();
	operaciones.soltarTodo();
});
</script>

<template>
  <WindowAppLayout>
    <RouterView />
    <!-- El panel de la operación vive en el marco y no en una pantalla: sigue
         ahí al cambiar de sección, que es justo lo que hace falta mientras algo
         se instala. -->
    <OperationPanel />
  </WindowAppLayout>
</template>
