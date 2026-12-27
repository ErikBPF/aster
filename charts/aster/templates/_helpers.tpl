{{/* Pools render into the server's env syntax: id;kind;endpoint[;option] */}}
{{- define "aster.engines" -}}
{{- $items := list -}}
{{- range $index, $_ := .Values.engines -}}
{{- $spec := printf "%s;%s;%s" .id .kind .endpoint -}}
{{- if .passthroughCaConfigMap -}}
{{- if or (ne .kind "trino") (not (hasPrefix "https://" .endpoint)) -}}
{{- fail "passthroughCaConfigMap requires HTTPS Trino" -}}
{{- end -}}
{{- $spec = printf "%s;%s;;/etc/aster/trino-%d/ca.crt;passthrough" $spec (default "" .routingGroup) $index -}}
{{- else if .routingGroup -}}
{{- $spec = printf "%s;%s" $spec .routingGroup -}}
{{- end -}}
{{- $items = append $items $spec -}}
{{- end -}}
{{- join "," $items -}}
{{- end -}}

{{- define "aster.catalogs" -}}
{{- $items := list -}}
{{- range .Values.catalogs -}}
{{- $spec := printf "%s;%s;%s" .id .kind .endpoint -}}
{{- if .protected -}}
{{/* A protected catalog carries no server credential: leave token and credential
empty and mark the seventh field, so the server browses with the caller's token. */}}
{{- $spec = printf "%s;%s;;;protected" $spec (default "" .catalog) -}}
{{- else -}}
{{- if .catalog -}}{{- $spec = printf "%s;%s" $spec .catalog -}}{{- end -}}
{{- end -}}
{{- $items = append $items $spec -}}
{{- end -}}
{{- join "," $items -}}
{{- end -}}

{{/* Secret holding database_url, state_url, oidc_client_secret. */}}
{{- define "aster.secretName" -}}
{{- default (printf "%s-aster" .Release.Name) .Values.secrets.existingSecret -}}
{{- end -}}

{{/* Host of the metadata database: the in-chart service, or database.host. */}}
{{- define "aster.databaseHost" -}}
{{- default (printf "%s-postgres" .Release.Name) .Values.database.host -}}
{{- end -}}

{{/* Host of the bundled valkey service. */}}
{{- define "aster.stateHost" -}}
{{- printf "%s-valkey" .Release.Name -}}
{{- end -}}

{{/* The ConfigMap may carry public policy fields only. Leave grant semantics to Aster. */}}
{{- define "aster.policyFields" -}}
{{- $record := index . 0 -}}
{{- $fields := index . 1 -}}
{{- if or (not (kindIs "map" $record)) (ne (len $fields) (len $record)) -}}
{{- fail "invalid managed policy fields" -}}
{{- end -}}
{{- range $key, $type := $fields -}}
{{- if not (kindIs $type (index $record $key)) }}{{ fail "invalid managed policy fields" }}{{ end -}}
{{- end -}}
{{- end -}}
