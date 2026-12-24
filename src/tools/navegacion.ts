/**
 * Traducción de una acción de navegación a un destino de vue-router.
 *
 * El ruteo semántico de un `vsk-store://…` (qué es un paquete, una búsqueda,
 * una categoría o una sección) vive del lado de Rust: el backend parsea y
 * valida el enlace y entrega una `AccionNavegacion` ya resuelta. Acá sólo se
 * traduce esa acción a la ruta, así el frontend no re-parsea el deep-link ni
 * duplica sus reglas.
 */

import type { RouteLocationRaw } from 'vue-router';
import type { AccionNavegacion } from '@/tools/api';

export function destinoDe(accion: AccionNavegacion): RouteLocationRaw {
	switch (accion.tipo) {
		case 'detalle':
			return { name: 'detalle', params: { origen: accion.origen, nombre: accion.nombre } };
		case 'buscar':
			return { name: 'descubrir', query: { q: accion.texto } };
		case 'categoria':
			return { name: 'descubrir', query: { cat: accion.id } };
		case 'seccion':
			return { name: accion.nombre };
		default: {
			// Si se agrega una variante y falta el caso, esto no compila.
			const _exhaustivo: never = accion;
			return _exhaustivo;
		}
	}
}
