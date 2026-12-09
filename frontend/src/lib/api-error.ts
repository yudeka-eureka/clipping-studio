export class ApiError extends Error {
  status: number;
  detail: unknown;
  retryAfter?: number | undefined;

  constructor(status: number, message: string, detail?: unknown, retryAfter?: number) {
    super(message);
    this.name = "ApiError";
    this.status = status;
    this.detail = detail;
    this.retryAfter = retryAfter;
  }
}
