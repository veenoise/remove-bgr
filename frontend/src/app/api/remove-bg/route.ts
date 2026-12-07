import { NextRequest, NextResponse } from "next/server";

const BACKEND_URL = process.env.BACKEND_URL ?? "http://127.0.0.1:8080";

export async function POST(request: NextRequest) {
  const format = request.nextUrl.searchParams.get("format");
  const targetUrl = new URL(`${BACKEND_URL}/v1/remove-bg`);
  if (format === "png" || format === "webp") {
    targetUrl.searchParams.set("format", format);
  }

  const contentType = request.headers.get("content-type");
  const headers = new Headers();
  if (contentType) {
    headers.set("content-type", contentType);
  }
  const visitorIp =
    request.headers.get("cf-connecting-ip") ??
    request.headers.get("x-forwarded-for");
  if (visitorIp) {
    headers.set("x-forwarded-for", visitorIp);
  }

  try {
    const body = await request.arrayBuffer();
    const upstream = await fetch(targetUrl, {
      method: "POST",
      headers,
      body,
      cache: "no-store",
    });

    const responseHeaders = new Headers();
    const upstreamType = upstream.headers.get("content-type");
    if (upstreamType) {
      responseHeaders.set("content-type", upstreamType);
    }
    const disposition = upstream.headers.get("content-disposition");
    if (disposition) {
      responseHeaders.set("content-disposition", disposition);
    }
    const retryAfter = upstream.headers.get("retry-after");
    if (retryAfter) {
      responseHeaders.set("retry-after", retryAfter);
    }
    responseHeaders.set("cache-control", "no-store");

    const responseBody = await upstream.arrayBuffer();
    return new NextResponse(responseBody, {
      status: upstream.status,
      headers: responseHeaders,
    });
  } catch {
    return NextResponse.json(
      {
        error: {
          code: "BACKEND_UNAVAILABLE",
          message: "The photo service is not reachable right now.",
        },
      },
      { status: 502 },
    );
  }
}
