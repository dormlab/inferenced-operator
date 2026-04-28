{{- define "inferenced-operator.fullname" -}}
{{- default .Chart.Name .Values.fullnameOverride | trunc 63 | trimSuffix "-" -}}
{{- end -}}

{{- define "inferenced-operator.serviceAccountName" -}}
{{- if .Values.serviceAccount.create -}}
{{- default (include "inferenced-operator.fullname" .) .Values.serviceAccount.name -}}
{{- else -}}
{{- default "default" .Values.serviceAccount.name -}}
{{- end -}}
{{- end -}}

{{- define "inferenced-operator.labels" -}}
app.kubernetes.io/name: {{ include "inferenced-operator.fullname" . }}
app.kubernetes.io/instance: {{ .Release.Name }}
app.kubernetes.io/version: {{ .Chart.AppVersion | quote }}
app.kubernetes.io/managed-by: {{ .Release.Service }}
helm.sh/chart: {{ printf "%s-%s" .Chart.Name .Chart.Version | replace "+" "_" }}
{{- end -}}

{{- define "inferenced-operator.selectorLabels" -}}
app.kubernetes.io/name: {{ include "inferenced-operator.fullname" . }}
app.kubernetes.io/instance: {{ .Release.Name }}
{{- end -}}
