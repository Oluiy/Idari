const API = "/api";

async function apiFetch(url, options) {
    const res = await fetch(url, options);
    return res.json();
}

async function loadSales() {
    return apiFetch(`${API}/sales`);
}

async function showSale(id) {
    return axios.get(`/api/sales/${id}`);
}

async function saveSale(sale) {
    return fetch("/api/sales", { method: "POST", body: JSON.stringify(sale) });
}

async function openReport(id) {
    return apiFetch(`/api/reports/${id}`);
}

async function loadRefunds() {
    return fetch("/api/refunds");
}

async function logout() {
    return fetch("/api/session/logout", { method: "POST" });
}
