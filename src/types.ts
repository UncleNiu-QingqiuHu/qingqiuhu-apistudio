export interface KV {
  key: string;
  value: string;
  enabled: boolean;
}

export interface ApiDoc {
  id: number;
  name: string;
  method: string;
  url: string;
  headers: KV[];
  query: KV[];
  body: string;
  body_type: string;
  updated_at: string;
}

export interface HttpResponsePayload {
  status: number;
  status_text: string;
  headers: KV[];
  body: string;
  duration_ms: number;
  size_bytes: number;
  truncated: boolean;
}
